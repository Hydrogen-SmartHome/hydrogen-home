//! Sunrise and sunset from latitude/longitude (NOAA sunrise equation, ±2 min).

use chrono::{DateTime, Datelike, NaiveDate, TimeZone, Utc};

const J1970: f64 = 2440587.5;

fn jd_to_utc(j: f64) -> DateTime<Utc> {
    let ms = ((j - J1970) * 86_400_000.0).round() as i64;
    Utc.timestamp_millis_opt(ms).single().unwrap_or_default()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Sun {
    Normal { rise: DateTime<Utc>, set: DateTime<Utc> },
    /// The sun never sets on this day.
    AlwaysUp,
    /// The sun never rises on this day.
    AlwaysDown,
}

/// Sun times for the given calendar date (UTC date) at a location (east positive).
pub fn sun_times(date: NaiveDate, lat: f64, lon: f64) -> Sun {
    let days = date.signed_duration_since(NaiveDate::from_ymd_opt(1970, 1, 1).unwrap()).num_days() as f64;
    let j_date = days + J1970 + 0.5;
    let n = (j_date - 2451545.0 + 0.0008).round();
    let j_star = n - lon / 360.0;
    let m = (357.5291 + 0.98560028 * j_star).rem_euclid(360.0).to_radians();
    let c = 1.9148 * m.sin() + 0.02 * (2.0 * m).sin() + 0.0003 * (3.0 * m).sin();
    let lambda = (m.to_degrees() + c + 180.0 + 102.9372).rem_euclid(360.0).to_radians();
    let j_transit = 2451545.0 + j_star + 0.0053 * m.sin() - 0.0069 * (2.0 * lambda).sin();
    let sin_d = lambda.sin() * 23.4397f64.to_radians().sin();
    let cos_d = sin_d.asin().cos();
    let phi = lat.to_radians();
    let cos_w = ((-0.833f64).to_radians().sin() - phi.sin() * sin_d) / (phi.cos() * cos_d);
    if cos_w < -1.0 {
        return Sun::AlwaysUp;
    }
    if cos_w > 1.0 {
        return Sun::AlwaysDown;
    }
    let w = cos_w.acos().to_degrees();
    Sun::Normal { rise: jd_to_utc(j_transit - w / 360.0), set: jd_to_utc(j_transit + w / 360.0) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SunEvent {
    Sunrise,
    Sunset,
}

/// The next occurrence of `event` (plus offset) strictly after `after`.
pub fn next_event(event: SunEvent, offset_min: i64, lat: f64, lon: f64, after: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let start = after.date_naive().pred_opt()?;
    for d in 0..400 {
        let date = start + chrono::Duration::days(d);
        if let Sun::Normal { rise, set } = sun_times(date, lat, lon) {
            let t = if event == SunEvent::Sunrise { rise } else { set } + chrono::Duration::minutes(offset_min);
            if t > after {
                return Some(t);
            }
        }
    }
    None
}

/// Whether the sun is up at `t`.
pub fn is_up(lat: f64, lon: f64, t: DateTime<Utc>) -> bool {
    for d in [-1, 0, 1] {
        let date = t.date_naive() + chrono::Duration::days(d);
        match sun_times(date, lat, lon) {
            Sun::Normal { rise, set } if t >= rise && t < set => return true,
            Sun::AlwaysUp if date.day() == t.day() => return true,
            _ => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: DateTime<Utc>, h: u32, m: u32) {
        let want = a.date_naive().and_hms_opt(h, m, 0).unwrap().and_utc();
        let diff = (a - want).num_seconds().abs();
        assert!(diff < 180, "{a} vs {want}");
    }

    #[test]
    fn berlin_midsummer() {
        let Sun::Normal { rise, set } = sun_times(NaiveDate::from_ymd_opt(2024, 6, 21).unwrap(), 52.52, 13.405) else { panic!() };
        close(rise, 2, 43);
        close(set, 19, 33);
    }

    #[test]
    fn sydney_and_polar() {
        let Sun::Normal { rise, set } = sun_times(NaiveDate::from_ymd_opt(2024, 12, 21).unwrap(), -33.87, 151.21) else { panic!() };
        close(rise, 18, 41); // 05:41 AEDT the same local day, previous UTC day offset handled by date
        close(set, 9, 5);
        assert_eq!(sun_times(NaiveDate::from_ymd_opt(2024, 6, 21).unwrap(), 78.2, 15.6), Sun::AlwaysUp);
        assert_eq!(sun_times(NaiveDate::from_ymd_opt(2024, 12, 21).unwrap(), 78.2, 15.6), Sun::AlwaysDown);
    }

    #[test]
    fn next_sunset_and_is_up() {
        let noon = Utc.with_ymd_and_hms(2024, 6, 21, 12, 0, 0).unwrap();
        let next = next_event(SunEvent::Sunset, -30, 52.52, 13.405, noon).unwrap();
        close(next, 19, 3);
        assert!(is_up(52.52, 13.405, noon));
        assert!(!is_up(52.52, 13.405, Utc.with_ymd_and_hms(2024, 6, 21, 23, 0, 0).unwrap()));
    }
}
