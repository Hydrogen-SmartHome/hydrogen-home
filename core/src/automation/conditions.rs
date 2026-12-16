//! Condition evaluation. Pure: everything comes in through `Ctx`.

use std::sync::Arc;

use chrono::{DateTime, Datelike, Local, Timelike};
use serde_json::Value;

use super::model::{parse_hhmm, Condition, Weekday};
use crate::model::State;
use crate::sun::{self, Sun, SunEvent};

pub struct Ctx<'a> {
    pub state: &'a dyn Fn(&str) -> Option<Arc<State>>,
    pub now: DateTime<Local>,
    /// (latitude, longitude), if configured.
    pub location: Option<(f64, f64)>,
    /// Presence/occupancy sensors used when a presence condition names none.
    pub presence_sensors: Vec<String>,
}

/// The value a condition looks at: the state, or one attribute of it.
pub fn subject(s: &State, attribute: &Option<String>) -> Value {
    match attribute {
        Some(a) => s.attributes.get(a).cloned().unwrap_or(Value::Null),
        None => s.value.clone(),
    }
}

/// Loose equality so "on" matches true and "21" matches 21.
pub fn same(a: &Value, b: &Value) -> bool {
    if a == b {
        return true;
    }
    match (a, b) {
        (Value::Number(x), Value::String(s)) | (Value::String(s), Value::Number(x)) => s.trim().parse::<f64>().ok() == x.as_f64(),
        (Value::Bool(x), Value::String(s)) | (Value::String(s), Value::Bool(x)) => s == if *x { "on" } else { "off" },
        _ => false,
    }
}

pub fn as_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn weekday_ok(days: &[Weekday], now: &DateTime<Local>) -> bool {
    days.is_empty() || days.iter().any(|d| d.matches(now.weekday()))
}

pub fn check_all(cs: &[Condition], ctx: &Ctx) -> bool {
    cs.iter().all(|c| check(c, ctx))
}

pub fn check(c: &Condition, ctx: &Ctx) -> bool {
    match c {
        Condition::State { entity_id, state, attribute, for_s } => {
            let Some(s) = (ctx.state)(entity_id) else { return false };
            let v = subject(&s, attribute);
            if !state.iter().any(|want| same(&v, want)) {
                return false;
            }
            match for_s {
                Some(secs) => ctx.now.timestamp_millis() - s.last_changed >= (*secs as i64) * 1000,
                None => true,
            }
        }
        Condition::Numeric { entity_id, attribute, above, below } => {
            let Some(n) = (ctx.state)(entity_id).and_then(|s| as_f64(&subject(&s, attribute))) else { return false };
            above.is_none_or(|a| n > a) && below.is_none_or(|b| n < b)
        }
        Condition::Time { after, before, weekdays } => {
            if !weekday_ok(weekdays, &ctx.now) {
                return false;
            }
            let now = ctx.now.num_seconds_from_midnight();
            let a = after.as_deref().and_then(parse_hhmm);
            let b = before.as_deref().and_then(parse_hhmm);
            match (a, b) {
                (Some(a), Some(b)) if a <= b => now >= a && now < b,
                (Some(a), Some(b)) => now >= a || now < b, // wraps midnight
                (Some(a), None) => now >= a,
                (None, Some(b)) => now < b,
                (None, None) => true,
            }
        }
        Condition::Sun { after, before } => {
            let Some((lat, lon)) = ctx.location else { return false };
            let utc = ctx.now.with_timezone(&chrono::Utc);
            let (rise, set) = match sun::sun_times(ctx.now.date_naive(), lat, lon) {
                Sun::Normal { rise, set } => (rise, set),
                Sun::AlwaysUp => return matches!((after, before), (Some(SunEvent::Sunrise), _) | (None, Some(SunEvent::Sunset))),
                Sun::AlwaysDown => return matches!((after, before), (Some(SunEvent::Sunset), _) | (None, Some(SunEvent::Sunrise))),
            };
            let at = |e: &SunEvent| if *e == SunEvent::Sunrise { rise } else { set };
            match (after, before) {
                (Some(SunEvent::Sunset), Some(SunEvent::Sunrise)) => !sun::is_up(lat, lon, utc),
                (Some(SunEvent::Sunrise), Some(SunEvent::Sunset)) => sun::is_up(lat, lon, utc),
                (Some(a), Some(b)) => utc >= at(a) && utc < at(b),
                (Some(a), None) => utc >= at(a),
                (None, Some(b)) => utc < at(b),
                (None, None) => true,
            }
        }
        Condition::Presence { entity_id, present } => {
            let ids = if entity_id.is_empty() { &ctx.presence_sensors } else { entity_id };
            let anyone = ids.iter().filter_map(|id| (ctx.state)(id)).any(|s| same(&s.value, &Value::String("on".into())) || s.value == "home");
            anyone == *present
        }
        Condition::And { conditions } => conditions.iter().all(|c| check(c, ctx)),
        Condition::Or { conditions } => conditions.iter().any(|c| check(c, ctx)),
        Condition::Not { conditions } => !conditions.iter().any(|c| check(c, ctx)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use serde_json::json;
    use std::collections::HashMap;

    fn st(v: Value, changed: i64) -> Arc<State> {
        Arc::new(State { value: v, attributes: json!({"brightness": 120}).as_object().unwrap().clone(), last_changed: changed, last_updated: changed })
    }

    fn eval(c: Value, now: DateTime<Local>, states: &HashMap<&str, Arc<State>>) -> bool {
        let c: Condition = serde_json::from_value(c).unwrap();
        let lookup = |id: &str| states.get(id).cloned();
        let ctx = Ctx { state: &lookup, now, location: Some((52.52, 13.405)), presence_sensors: vec!["binary_sensor.home".into()] };
        check(&c, &ctx)
    }

    #[test]
    fn state_numeric_and_logic() {
        let now = Local.with_ymd_and_hms(2024, 6, 21, 12, 0, 0).unwrap();
        let ms = now.timestamp_millis();
        let s = HashMap::from([
            ("light.a", st(json!("on"), ms - 600_000)),
            ("sensor.t", st(json!(21.5), ms)),
            ("binary_sensor.home", st(json!("on"), ms)),
        ]);
        assert!(eval(json!({"type": "state", "entity_id": "light.a", "state": "on"}), now, &s));
        assert!(eval(json!({"type": "state", "entity_id": "light.a", "state": ["off", "on"], "for_s": 300}), now, &s));
        assert!(!eval(json!({"type": "state", "entity_id": "light.a", "state": "on", "for_s": 900}), now, &s));
        assert!(eval(json!({"type": "state", "entity_id": "light.a", "attribute": "brightness", "state": "120"}), now, &s));
        assert!(eval(json!({"type": "numeric", "entity_id": "sensor.t", "above": 20, "below": 22}), now, &s));
        assert!(!eval(json!({"type": "numeric", "entity_id": "sensor.missing", "above": 0}), now, &s));
        assert!(eval(json!({"type": "or", "conditions": [{"type": "state", "entity_id": "light.a", "state": "off"}, {"type": "presence"}]}), now, &s));
        assert!(eval(json!({"type": "not", "conditions": [{"type": "presence", "present": false}]}), now, &s));
    }

    #[test]
    fn time_windows() {
        let s = HashMap::new();
        let at = |h, m| Local.with_ymd_and_hms(2024, 6, 21, h, m, 0).unwrap(); // a Friday
        let night = json!({"type": "time", "after": "22:00", "before": "06:00"});
        assert!(eval(night.clone(), at(23, 0), &s));
        assert!(eval(night.clone(), at(5, 59), &s));
        assert!(!eval(night, at(12, 0), &s));
        assert!(eval(json!({"type": "time", "after": "08:00", "weekdays": ["fri"]}), at(9, 0), &s));
        assert!(!eval(json!({"type": "time", "weekdays": ["sat", "sun"]}), at(9, 0), &s));
    }

    #[test]
    fn sun_windows() {
        let s = HashMap::new();
        let utc = |h| chrono::Utc.with_ymd_and_hms(2024, 6, 21, h, 0, 0).unwrap().with_timezone(&Local);
        let dark = json!({"type": "sun", "after": "sunset", "before": "sunrise"});
        assert!(eval(dark.clone(), utc(22), &s));
        assert!(!eval(dark, utc(12), &s));
        assert!(eval(json!({"type": "sun", "after": "sunrise", "before": "sunset"}), utc(12), &s));
    }
}
