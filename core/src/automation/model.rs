//! Automation definitions: trigger → condition → action, stored as JSON.
//!
//! The JSON the user saves is stored verbatim; this typed model is used to validate
//! it and to run it. Saving never rewrites what the user wrote, which is what keeps the
//! visual editor and the code editor in lossless round-trip.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::services::Target;
use crate::sun::SunEvent;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Automation {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub mode: Mode,
    pub triggers: Vec<Trigger>,
    #[serde(default)]
    pub conditions: Vec<Condition>,
    pub actions: Vec<Action>,
}

fn yes() -> bool {
    true
}

/// What happens when an automation is triggered while it is still running.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Cancel the running instance and start over (motion lights).
    #[default]
    Restart,
    /// Ignore the new trigger.
    Single,
    /// Run after the current one finishes.
    Queued,
    /// Run alongside.
    Parallel,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Trigger {
    /// An entity's state changes. `to`/`from` match the value; `above`/`below` numeric
    /// thresholds fire when crossed; `for_s` requires the new state to hold that long.
    State {
        entity_id: String,
        #[serde(default)]
        to: Option<Value>,
        #[serde(default)]
        from: Option<Value>,
        #[serde(default)]
        above: Option<f64>,
        #[serde(default)]
        below: Option<f64>,
        #[serde(default)]
        attribute: Option<String>,
        #[serde(default)]
        for_s: Option<u64>,
    },
    /// Every day at a local time "HH:MM" (optionally on certain weekdays).
    Time {
        at: String,
        #[serde(default)]
        weekdays: Vec<Weekday>,
    },
    /// Cron expression with seconds: "0 */15 * * * *".
    Cron { expr: String },
    /// Sunrise or sunset, with an offset in minutes.
    Sun {
        event: SunEvent,
        #[serde(default)]
        offset_min: i64,
    },
    /// POST /api/webhook/<id>.
    Webhook { id: String },
    /// A momentary device event, e.g. a button press.
    Event {
        entity_id: String,
        #[serde(default)]
        event: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Weekday {
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
    Sat,
    Sun,
}

impl Weekday {
    pub fn matches(self, d: chrono::Weekday) -> bool {
        use chrono::Weekday as W;
        matches!(
            (self, d),
            (Self::Mon, W::Mon) | (Self::Tue, W::Tue) | (Self::Wed, W::Wed) | (Self::Thu, W::Thu) | (Self::Fri, W::Fri) | (Self::Sat, W::Sat) | (Self::Sun, W::Sun)
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Condition {
    /// Entity value (or attribute) equals one of `state`.
    State {
        entity_id: String,
        #[serde(deserialize_with = "one_or_many_values")]
        state: Vec<Value>,
        #[serde(default)]
        attribute: Option<String>,
        #[serde(default)]
        for_s: Option<u64>,
    },
    Numeric {
        entity_id: String,
        #[serde(default)]
        attribute: Option<String>,
        #[serde(default)]
        above: Option<f64>,
        #[serde(default)]
        below: Option<f64>,
    },
    /// Local time window; `after` > `before` wraps midnight.
    Time {
        #[serde(default)]
        after: Option<String>,
        #[serde(default)]
        before: Option<String>,
        #[serde(default)]
        weekdays: Vec<Weekday>,
    },
    /// "after sunset", "before sunrise", or both for "while dark".
    Sun {
        #[serde(default)]
        after: Option<SunEvent>,
        #[serde(default)]
        before: Option<SunEvent>,
    },
    /// Someone is (or nobody is) home, judged by presence/occupancy sensors.
    Presence {
        #[serde(default)]
        entity_id: Vec<String>,
        #[serde(default = "yes")]
        present: bool,
    },
    And { conditions: Vec<Condition> },
    Or { conditions: Vec<Condition> },
    Not { conditions: Vec<Condition> },
}

fn one_or_many_values<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Value>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Array(a) => a,
        v => vec![v],
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    /// Call a service, e.g. light.turn_on.
    Call {
        domain: String,
        service: String,
        #[serde(default)]
        target: Target,
        #[serde(default)]
        data: Value,
    },
    Delay { seconds: f64 },
    /// Wait until an entity has a state (optionally for a while), with a timeout.
    Wait {
        entity_id: String,
        #[serde(deserialize_with = "one_or_many_values")]
        state: Vec<Value>,
        #[serde(default)]
        for_s: Option<u64>,
        #[serde(default)]
        timeout_s: Option<u64>,
        /// Keep going after a timeout instead of stopping.
        #[serde(default = "yes")]
        continue_on_timeout: bool,
    },
    Shopping { name: String },
    Notify {
        message: String,
        #[serde(default)]
        title: Option<String>,
    },
    Scene { scene_id: String },
    /// Stop here unless the conditions hold.
    Condition { conditions: Vec<Condition> },
    Lua { code: String },
}

impl Automation {
    /// Parse and check an automation. Returns human-readable problems.
    pub fn parse(v: &Value) -> Result<Automation, String> {
        let a: Automation = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
        if a.name.trim().is_empty() {
            return Err("name must not be empty".into());
        }
        if a.triggers.is_empty() {
            return Err("an automation needs at least one trigger".into());
        }
        for t in &a.triggers {
            match t {
                Trigger::Time { at, .. } => {
                    parse_hhmm(at).ok_or_else(|| format!("time {at:?} must be HH:MM"))?;
                }
                Trigger::Cron { expr } => {
                    expr.parse::<cron::Schedule>().map_err(|e| format!("cron {expr:?}: {e}"))?;
                }
                Trigger::Webhook { id } if id.len() < 8 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') => {
                    return Err("webhook id must be at least 8 letters, digits, - or _".into());
                }
                _ => {}
            }
        }
        fn check_conditions(cs: &[Condition]) -> Result<(), String> {
            for c in cs {
                match c {
                    Condition::Time { after, before, .. } => {
                        for t in [after, before].into_iter().flatten() {
                            parse_hhmm(t).ok_or_else(|| format!("time {t:?} must be HH:MM"))?;
                        }
                    }
                    Condition::And { conditions } | Condition::Or { conditions } | Condition::Not { conditions } => check_conditions(conditions)?,
                    _ => {}
                }
            }
            Ok(())
        }
        check_conditions(&a.conditions)?;
        for act in &a.actions {
            match act {
                Action::Shopping { name } if name.trim().is_empty() || name.len() > 160 => return Err("Enter a shopping item up to 160 bytes".into()),
                Action::Condition { conditions } => check_conditions(conditions)?,
                Action::Delay { seconds } if !(0.0..=86_400.0 * 7.0).contains(seconds) => return Err("delay must be 0 s to 7 days".into()),
                Action::Lua { code } if code.len() > 64 * 1024 => return Err("Lua code is limited to 64 KB".into()),
                _ => {}
            }
        }
        Ok(a)
    }
}

/// "HH:MM" or "HH:MM:SS" -> seconds after midnight.
pub fn parse_hhmm(s: &str) -> Option<u32> {
    let mut it = s.trim().split(':');
    let h: u32 = it.next()?.parse().ok()?;
    let m: u32 = it.next()?.parse().ok()?;
    let sec: u32 = it.next().map(|x| x.parse().ok()).unwrap_or(Some(0))?;
    (h < 24 && m < 60 && sec < 60 && it.next().is_none()).then_some(h * 3600 + m * 60 + sec)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    pub fn hallway() -> Value {
        json!({
            "name": "Hallway motion light",
            "triggers": [{"type": "state", "entity_id": "binary_sensor.hallway_motion", "to": "on"}],
            "conditions": [{"type": "sun", "after": "sunset", "before": "sunrise"}],
            "actions": [
                {"type": "call", "domain": "light", "service": "turn_on", "target": {"entity_id": "light.hallway"}},
                {"type": "wait", "entity_id": "binary_sensor.hallway_motion", "state": "off", "for_s": 300, "timeout_s": 3600},
                {"type": "call", "domain": "light", "service": "turn_off", "target": {"entity_id": "light.hallway"}}
            ]
        })
    }

    #[test]
    fn parses_and_validates() {
        let a = Automation::parse(&hallway()).unwrap();
        assert_eq!(a.mode, Mode::Restart);
        assert!(a.enabled);
        assert!(matches!(&a.actions[1], Action::Wait { state, .. } if state == &vec![json!("off")]));

        let mut bad = hallway();
        bad["triggers"] = json!([]);
        assert!(Automation::parse(&bad).is_err());
        bad["triggers"] = json!([{"type": "time", "at": "25:00"}]);
        assert!(Automation::parse(&bad).unwrap_err().contains("HH:MM"));
        bad["triggers"] = json!([{"type": "cron", "expr": "every tuesday"}]);
        assert!(Automation::parse(&bad).is_err());
        bad["triggers"] = json!([{"type": "teleport"}]);
        assert!(Automation::parse(&bad).is_err());
    }

    #[test]
    fn hhmm() {
        assert_eq!(parse_hhmm("07:30"), Some(27000));
        assert_eq!(parse_hhmm("23:59:59"), Some(86399));
        assert_eq!(parse_hhmm("24:00"), None);
        assert_eq!(parse_hhmm("7"), None);
    }
}
