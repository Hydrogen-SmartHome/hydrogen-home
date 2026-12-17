//! Energy dashboard: turns cumulative meter readings into consumption per period.
//!
//! Meters are sensors that count up (kWh, Wh or MWh). Usage in a period is the sum of
//! increases between consecutive readings. A big drop is a meter reset (a replaced
//! meter or a device that restarted its counter): the new reading counts from zero.
//! Small drops are rounding noise and are ignored.

use std::collections::BTreeMap;

use anyhow::{bail, Result};
use axum::extract::{Query, State};
use axum::Json;
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::Row;

use crate::api::{Admin, ApiError, ApiResult, AppState, CurrentUser};
use crate::db::{self, Db};
use crate::history::B1H;
use crate::model::EntityKind;
use crate::util::now_ms;
use crate::App;

const KEY: &str = "energy.config";

/// A drop to below this share of the previous reading counts as a meter reset.
const RESET_RATIO: f64 = 0.9;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EnergyConfig {
    /// Electricity bought from the grid.
    pub grid_import: Vec<String>,
    /// Electricity sold back to the grid.
    pub grid_export: Vec<String>,
    /// Solar production.
    pub solar: Vec<String>,
    /// Energy into and out of a home battery.
    pub battery_charge: Vec<String>,
    pub battery_discharge: Vec<String>,
    /// Individual devices with their own energy meter.
    pub devices: Vec<String>,
    /// Price per kWh bought, and paid per kWh exported.
    pub price: Option<f64>,
    pub export_price: Option<f64>,
    pub currency: Option<String>,
}

pub const SOURCES: [&str; 5] = ["grid_import", "grid_export", "solar", "battery_charge", "battery_discharge"];

impl EnergyConfig {
    fn source(&self, name: &str) -> &[String] {
        match name {
            "grid_import" => &self.grid_import,
            "grid_export" => &self.grid_export,
            "solar" => &self.solar,
            "battery_charge" => &self.battery_charge,
            "battery_discharge" => &self.battery_discharge,
            _ => &[],
        }
    }

    fn all_meters(&self) -> impl Iterator<Item = &String> {
        SOURCES.iter().flat_map(|s| self.source(s)).chain(&self.devices)
    }
}

pub async fn load(db: &Db) -> Result<EnergyConfig> {
    Ok(db::kv_get_json(db, KEY).await?.unwrap_or_default())
}

/// kWh per unit, for the units an energy meter may use.
pub fn kwh_factor(unit: Option<&str>) -> Option<f64> {
    match unit?.trim() {
        "kWh" | "kwh" => Some(1.0),
        "Wh" | "wh" => Some(0.001),
        "MWh" | "mwh" => Some(1000.0),
        _ => None,
    }
}

fn validate(app: &App, c: &EnergyConfig) -> Result<()> {
    for id in c.all_meters() {
        let Some(e) = app.registry.entity(id) else { bail!("unknown entity {id}") };
        if e.kind != EntityKind::Sensor || kwh_factor(e.unit.as_deref()).is_none() {
            bail!("{id} is not an energy meter (a sensor in kWh, Wh or MWh)");
        }
    }
    for p in [c.price, c.export_price].into_iter().flatten() {
        if !p.is_finite() || !(0.0..=100.0).contains(&p) {
            bail!("prices must be between 0 and 100 per kWh");
        }
    }
    if c.currency.as_deref().is_some_and(|s| s.chars().count() > 8) {
        bail!("currency is too long");
    }
    Ok(())
}

/// Readings of one meter as (ts, value), oldest first: the reading in effect at `from`
/// followed by every reading up to `to`. Hourly history fills in where raw samples
/// have been pruned.
pub async fn readings(db: &Db, entity_id: &str, from: i64, to: i64) -> Result<Vec<(i64, f64)>> {
    let Some(eid): Option<i64> = sqlx::query_scalar("SELECT id FROM history_keys WHERE entity_id = ?").bind(entity_id).fetch_optional(db).await? else {
        return Ok(Vec::new());
    };
    // Raw samples are complete from their oldest row on (pruning keeps the newest row).
    let raw_start: Option<i64> = sqlx::query_scalar("SELECT min(ts) FROM history_raw WHERE eid = ?").bind(eid).fetch_one(db).await?;
    let raw_start = raw_start.unwrap_or(i64::MAX);
    let mut out = Vec::new();
    if from < raw_start {
        // An hour's last value is the reading at the end of that hour.
        let rows = sqlx::query("SELECT ts, last FROM history_1h WHERE eid = ? AND ts >= ? AND ts < ? ORDER BY ts")
            .bind(eid)
            .bind(from - 2 * B1H)
            .bind(raw_start.min(to))
            .fetch_all(db)
            .await?;
        for r in rows {
            let ts: i64 = r.get(0);
            if let Some(v) = r.get::<Option<String>, _>(1).and_then(|s| s.parse::<f64>().ok()) {
                out.push((ts + B1H - 1, v));
            }
        }
    }
    let carry = sqlx::query("SELECT ts, num FROM history_raw WHERE eid = ? AND ts < ? AND num IS NOT NULL ORDER BY ts DESC LIMIT 1")
        .bind(eid)
        .bind(from)
        .fetch_optional(db)
        .await?;
    let rows = sqlx::query("SELECT ts, num FROM history_raw WHERE eid = ? AND ts >= ? AND ts < ? AND num IS NOT NULL ORDER BY ts")
        .bind(eid)
        .bind(from)
        .bind(to)
        .fetch_all(db)
        .await?;
    for r in carry.into_iter().chain(rows) {
        out.push((r.get(0), r.get(1)));
    }
    out.sort_by_key(|p| p.0);
    out.dedup_by_key(|p| p.0);
    Ok(out)
}

/// Sum the increases between readings into buckets. `edges` has one more entry than
/// there are buckets; readings before `edges[0]` only set the baseline.
pub fn usage(readings: &[(i64, f64)], edges: &[i64]) -> Vec<f64> {
    let n = edges.len().saturating_sub(1);
    let mut out = vec![0.0; n];
    let mut prev: Option<f64> = None;
    for &(ts, v) in readings {
        if !v.is_finite() {
            continue;
        }
        let delta = match prev {
            None => 0.0,
            Some(p) if v >= p => v - p,
            Some(p) if v < p * RESET_RATIO || p <= 0.0 => v.max(0.0),
            // Rounding noise: keep the higher baseline so it isn't counted twice.
            Some(_) => continue,
        };
        prev = Some(v);
        if delta > 0.0 {
            // Bucket i covers [edges[i], edges[i+1]).
            let i = edges.partition_point(|e| *e <= ts);
            if i >= 1 && i <= n {
                out[i - 1] += delta;
            }
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Period {
    Day,
    Week,
    Month,
    Year,
}

fn local_midnight(d: NaiveDate) -> DateTime<Local> {
    let naive = d.and_hms_opt(0, 0, 0).unwrap();
    Local.from_local_datetime(&naive).earliest().unwrap_or_else(|| Local.from_utc_datetime(&naive))
}

/// Bucket edges (ms) for the period containing `date`, in the server's time zone.
pub fn edges(period: Period, date: NaiveDate) -> Vec<i64> {
    let ms = |d: DateTime<Local>| d.timestamp_millis();
    match period {
        Period::Day => {
            let start = local_midnight(date);
            let end = local_midnight(date + Duration::days(1));
            let mut v: Vec<i64> = (0..).map(|h| ms(start) + h * B1H).take_while(|t| *t < ms(end)).collect();
            v.push(ms(end));
            v
        }
        Period::Week => {
            let monday = date - Duration::days(date.weekday().num_days_from_monday() as i64);
            (0..=7).map(|d| ms(local_midnight(monday + Duration::days(d)))).collect()
        }
        Period::Month => {
            let first = date.with_day(1).unwrap();
            let next = if first.month() == 12 {
                NaiveDate::from_ymd_opt(first.year() + 1, 1, 1).unwrap()
            } else {
                NaiveDate::from_ymd_opt(first.year(), first.month() + 1, 1).unwrap()
            };
            let days = (next - first).num_days();
            (0..=days).map(|d| ms(local_midnight(first + Duration::days(d)))).collect()
        }
        Period::Year => (0..=12)
            .map(|m| {
                let (y, m) = (date.year() + (m / 12) as i32, (m % 12) + 1);
                ms(local_midnight(NaiveDate::from_ymd_opt(y, m as u32, 1).unwrap()))
            })
            .collect(),
    }
}

async fn meter_usage(app: &App, id: &str, e: &[i64]) -> Result<Vec<f64>> {
    let factor = app.registry.entity(id).and_then(|e| kwh_factor(e.unit.as_deref())).unwrap_or(1.0);
    let r = readings(&app.db, id, e[0], *e.last().unwrap()).await?;
    Ok(usage(&r, e).into_iter().map(|v| v * factor).collect())
}

fn add(a: &mut [f64], b: &[f64]) {
    for (x, y) in a.iter_mut().zip(b) {
        *x += y;
    }
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// Usage for a period: per-source and per-device series, totals and cost.
pub async fn report(app: &App, period: Period, date: NaiveDate) -> Result<Value> {
    let c = load(&app.db).await?;
    let e = edges(period, date);
    let n = e.len() - 1;
    let mut series: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
    for s in SOURCES {
        let mut sum = vec![0.0; n];
        for id in c.source(s) {
            add(&mut sum, &meter_usage(app, id, &e).await?);
        }
        series.insert(s, sum);
    }
    // What the home used: bought + produced - sold, adjusted for the battery.
    let consumption: Vec<f64> = (0..n)
        .map(|i| {
            let g = |k: &str| series[k][i];
            (g("grid_import") + g("solar") - g("grid_export") + g("battery_discharge") - g("battery_charge")).max(0.0)
        })
        .collect();
    let total = |v: &[f64]| v.iter().sum::<f64>();
    let mut devices = Vec::new();
    let mut tracked = 0.0;
    for id in &c.devices {
        let s = meter_usage(app, id, &e).await?;
        let kwh = total(&s);
        tracked += kwh;
        let name = app.registry.entity(id).map(|e| e.name).unwrap_or_else(|| id.clone());
        devices.push(json!({
            "entity_id": id, "name": name, "kwh": round3(kwh),
            "cost": c.price.map(|p| round3(kwh * p)),
            "series": s.iter().map(|v| round3(*v)).collect::<Vec<_>>(),
        }));
    }
    devices.sort_by(|a, b| b["kwh"].as_f64().partial_cmp(&a["kwh"].as_f64()).unwrap_or(std::cmp::Ordering::Equal));

    let t = |k: &str| total(&series[k]);
    let used = total(&consumption);
    let solar_self = (t("solar") - t("grid_export")).clamp(0.0, t("solar"));
    let cost = c.price.map(|p| t("grid_import") * p - c.export_price.unwrap_or(0.0) * t("grid_export"));
    let mut out_series = serde_json::Map::new();
    for (k, v) in &series {
        out_series.insert((*k).into(), json!(v.iter().map(|x| round3(*x)).collect::<Vec<_>>()));
    }
    out_series.insert("consumption".into(), json!(consumption.iter().map(|x| round3(*x)).collect::<Vec<_>>()));
    Ok(json!({
        "period": match period { Period::Day => "day", Period::Week => "week", Period::Month => "month", Period::Year => "year" },
        "date": date.to_string(),
        "edges": e,
        "now": now_ms(),
        "configured": c.all_meters().next().is_some(),
        "series": out_series,
        "totals": {
            "consumption": round3(used),
            "grid_import": round3(t("grid_import")),
            "grid_export": round3(t("grid_export")),
            "solar": round3(t("solar")),
            "battery_charge": round3(t("battery_charge")),
            "battery_discharge": round3(t("battery_discharge")),
            "self_sufficiency": if used > 0.0 { Some(round3(((used - t("grid_import")) / used).clamp(0.0, 1.0))) } else { None },
            "solar_self_consumed": round3(solar_self),
            "untracked": round3((used - tracked).max(0.0)),
            "cost": cost.map(round3),
        },
        "price": c.price,
        "export_price": c.export_price,
        "currency": c.currency.clone().unwrap_or_else(|| "EUR".into()),
        "devices": devices,
    }))
}

// ---- API ----

#[derive(Deserialize)]
pub struct ReportQuery {
    period: Option<Period>,
    /// YYYY-MM-DD, default today.
    date: Option<String>,
}

pub async fn get_report(State(app): State<AppState>, _u: CurrentUser, Query(q): Query<ReportQuery>) -> ApiResult<Json<Value>> {
    let date = match q.date.as_deref() {
        Some(d) => d.parse::<NaiveDate>().map_err(|_| ApiError::bad_request("date must be YYYY-MM-DD"))?,
        None => Local::now().date_naive(),
    };
    Ok(Json(report(&app, q.period.unwrap_or(Period::Day), date).await?))
}

pub async fn get_config(State(app): State<AppState>, _u: CurrentUser) -> ApiResult<Json<EnergyConfig>> {
    Ok(Json(load(&app.db).await?))
}

pub async fn put_config(State(app): State<AppState>, _a: Admin, Json(mut c): Json<EnergyConfig>) -> ApiResult<Json<EnergyConfig>> {
    for list in [&mut c.grid_import, &mut c.grid_export, &mut c.solar, &mut c.battery_charge, &mut c.battery_discharge, &mut c.devices] {
        let mut seen = std::collections::HashSet::new();
        list.retain(|id| seen.insert(id.clone()));
    }
    validate(&app, &c).map_err(|e| ApiError::bad_request(e.to_string()))?;
    db::kv_set_json(&app.db, KEY, &c).await?;
    Ok(Json(c))
}

/// Sensors that look like energy meters, for the setup form.
pub async fn candidates(State(app): State<AppState>, _u: CurrentUser) -> Json<Value> {
    let list: Vec<Value> = app
        .registry
        .entities()
        .into_iter()
        .filter(|e| e.kind == EntityKind::Sensor && kwh_factor(e.unit.as_deref()).is_some())
        .map(|e| json!({"entity_id": e.id, "name": e.name, "unit": e.unit, "device_class": e.device_class}))
        .collect();
    Json(json!(list))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_handles_resets_and_noise() {
        let e = [0, 10, 20, 30];
        // 100 -> 103 in bucket 0, noise drop to 102.99 ignored, reset to 0.5 in bucket 1, then +1.5.
        let r = [(-5, 100.0), (5, 103.0), (12, 102.99), (15, 0.5), (25, 2.0)];
        let u = usage(&r, &e);
        assert!((u[0] - 3.0).abs() < 1e-9, "{u:?}");
        assert!((u[1] - 0.5).abs() < 1e-9, "{u:?}");
        assert!((u[2] - 1.5).abs() < 1e-9, "{u:?}");
    }

    #[test]
    fn readings_before_the_window_only_set_the_baseline() {
        let u = usage(&[(-20, 5.0), (-10, 9.0), (1, 10.0), (99, 50.0)], &[0, 10]);
        assert_eq!(u, vec![1.0]);
        assert_eq!(usage(&[], &[0, 10, 20]), vec![0.0, 0.0]);
    }

    #[test]
    fn period_edges() {
        let d = NaiveDate::from_ymd_opt(2026, 2, 11).unwrap(); // a Wednesday
        let day = edges(Period::Day, d);
        assert!((23..=25).contains(&(day.len() - 1)));
        assert_eq!(edges(Period::Week, d).len(), 8);
        assert_eq!(edges(Period::Month, d).len(), 29);
        assert_eq!(edges(Period::Year, d).len(), 13);
        let w = edges(Period::Week, d);
        let monday = Local.timestamp_millis_opt(w[0]).unwrap();
        assert_eq!(monday.weekday(), chrono::Weekday::Mon);
        assert_eq!(monday.day(), 9);
    }

    #[test]
    fn units() {
        assert_eq!(kwh_factor(Some("Wh")), Some(0.001));
        assert_eq!(kwh_factor(Some("°C")), None);
        assert_eq!(kwh_factor(None), None);
    }

    #[tokio::test]
    async fn report_from_history() {
        let app = App::new(crate::Config::default(), crate::db::open_memory().await.unwrap()).await.unwrap();
        let ann = |uid: &str, unit: &str| crate::integration::Announcement {
            device: None,
            entities: vec![crate::registry::EntitySpec {
                unique_id: uid.into(),
                kind: EntityKind::Sensor,
                name: uid.into(),
                object_id: Some(uid.into()),
                device_unique_id: None,
                icon: None,
                device_class: Some("energy".into()),
                unit: Some(unit.into()),
                capabilities: Value::Null,
            }],
        };
        crate::integration::announce(&app, "t", ann("grid", "kWh")).await.unwrap();
        crate::integration::announce(&app, "t", ann("washer", "Wh")).await.unwrap();
        let date = NaiveDate::from_ymd_opt(2026, 3, 10).unwrap();
        let e = edges(Period::Day, date);
        for (i, (id, v)) in [("sensor.grid", 1000.0), ("sensor.washer", 0.0)].iter().enumerate() {
            sqlx::query("INSERT INTO history_keys (id, entity_id) VALUES (?, ?)").bind(i as i64 + 1).bind(id).execute(&app.db).await.unwrap();
            for h in 0..5 {
                // grid +2 kWh per hour, washer +500 Wh per hour
                let val = if *id == "sensor.grid" { v + 2.0 * h as f64 } else { v + 500.0 * h as f64 };
                sqlx::query("INSERT INTO history_raw (eid, ts, num) VALUES (?, ?, ?)").bind(i as i64 + 1).bind(e[0] + h * B1H + 60_000).bind(val).execute(&app.db).await.unwrap();
            }
        }
        db::kv_set_json(&app.db, KEY, &EnergyConfig { grid_import: vec!["sensor.grid".into()], devices: vec!["sensor.washer".into()], price: Some(0.3), ..Default::default() }).await.unwrap();
        let r = report(&app, Period::Day, date).await.unwrap();
        assert_eq!(r["totals"]["grid_import"], json!(8.0));
        assert_eq!(r["totals"]["consumption"], json!(8.0));
        assert_eq!(r["totals"]["untracked"], json!(6.0));
        assert_eq!(r["totals"]["cost"], json!(2.4));
        assert_eq!(r["devices"][0]["kwh"], json!(2.0));
        assert_eq!(r["series"]["grid_import"][1], json!(2.0));
        assert!(validate(&app, &EnergyConfig { solar: vec!["sensor.nope".into()], ..Default::default() }).is_err());
    }
}
