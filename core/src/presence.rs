//! People, zones and household presence.
//!
//! A person has trackers: entities that tell where they are. Hydrogen understands
//! presence binary sensors (on = home), sensors reporting "home"/"away"/a zone name,
//! and any entity with `latitude`/`longitude` attributes. People can also opt in to
//! sharing their phone's location from the web app while it is open.
//!
//! Each person becomes `sensor.person_<name>` with the value `home`, `away`, a zone
//! name or `unknown`. `binary_sensor.anyone_home` is on while at least one person is
//! home, so "when the last person leaves" is a state trigger on it turning off.
//!
//! Reports older than the stale limit are ignored. When nothing fresh is left the
//! person is `unknown`, which counts as away or not depending on the setting.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{bail, Result};
use axum::extract::{Path, State};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::api::{Admin, ApiError, ApiResult, AppState, CurrentUser};
use crate::db;
use crate::integration::{announce, Announcement};
use crate::model::{EntityKind, State as EntityState};
use crate::registry::EntitySpec;
use crate::state::{AttrMode, Event};
use crate::util::{now_ms, slugify};
use crate::App;

pub const INTEGRATION: &str = "presence";
pub const ANYONE_HOME: &str = "anyone_home";
const KEY: &str = "presence.config";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Person {
    pub id: String,
    pub name: String,
    /// Hydrogen account of this person; lets them share their location.
    #[serde(default)]
    pub user_id: Option<i64>,
    #[serde(default)]
    pub trackers: Vec<String>,
    /// The person agreed to share their phone's location.
    #[serde(default)]
    pub share_location: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Zone {
    pub id: String,
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
    pub radius_m: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Radius of the home zone around the home location.
    pub home_radius_m: f64,
    /// Ignore reports older than this.
    pub stale_after_min: u64,
    /// Treat a person with only stale reports as away (otherwise they don't change
    /// whether anyone is home).
    pub stale_is_away: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { home_radius_m: 100.0, stale_after_min: 720, stale_is_away: false }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub people: Vec<Person>,
    pub zones: Vec<Zone>,
    pub settings: Settings,
}

/// A location the person shared from the web app.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Shared {
    pub latitude: f64,
    pub longitude: f64,
    pub accuracy: f64,
    pub ts: i64,
}

/// Presence state kept by the core.
#[derive(Default)]
pub struct Presence {
    config: Mutex<Config>,
    shared: Mutex<HashMap<String, Shared>>,
}

/// One piece of evidence about where someone is.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub source: String,
    pub ts: i64,
    /// `home`, `away` or a zone name.
    pub place: String,
    pub coords: Option<(f64, f64, f64)>,
    /// Router- or sensor-based trackers that only say home/away.
    pub stationary: bool,
}

pub fn distance_m(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (la1, lo1, la2, lo2) = (a.0.to_radians(), a.1.to_radians(), b.0.to_radians(), b.1.to_radians());
    let h = ((la2 - la1) / 2.0).sin().powi(2) + la1.cos() * la2.cos() * ((lo2 - lo1) / 2.0).sin().powi(2);
    2.0 * 6_371_000.0 * h.sqrt().asin()
}

/// Which zone a coordinate is in: `home`, a zone name, or `away`. The accuracy
/// radius counts in the person's favour, and the smallest matching zone wins.
pub fn zone_for(lat: f64, lon: f64, accuracy: f64, home: Option<(f64, f64)>, settings: &Settings, zones: &[Zone]) -> String {
    let mut best: Option<(f64, String)> = None;
    let acc = accuracy.clamp(0.0, 500.0);
    if let Some(h) = home {
        if distance_m((lat, lon), h) <= settings.home_radius_m + acc {
            best = Some((settings.home_radius_m, "home".into()));
        }
    }
    for z in zones {
        if distance_m((lat, lon), (z.latitude, z.longitude)) <= z.radius_m + acc && best.as_ref().is_none_or(|b| z.radius_m < b.0) {
            best = Some((z.radius_m, z.name.clone()));
        }
    }
    best.map(|b| b.1).unwrap_or_else(|| "away".into())
}

/// Interpret a tracker entity's state.
pub fn report_from_state(source: &str, kind: EntityKind, s: &EntityState, home: Option<(f64, f64)>, settings: &Settings, zones: &[Zone]) -> Option<Report> {
    if let (Some(lat), Some(lon)) = (s.attributes.get("latitude").and_then(Value::as_f64), s.attributes.get("longitude").and_then(Value::as_f64)) {
        let acc = s.attributes.get("gps_accuracy").or(s.attributes.get("accuracy")).and_then(Value::as_f64).unwrap_or(0.0);
        return Some(Report {
            source: source.into(),
            ts: s.last_updated,
            place: zone_for(lat, lon, acc, home, settings, zones),
            coords: Some((lat, lon, acc)),
            stationary: false,
        });
    }
    let v = s.value.as_str()?.to_ascii_lowercase();
    let place = match (kind, v.as_str()) {
        (_, "unavailable" | "unknown") => return None,
        (EntityKind::BinarySensor, "on") | (_, "home") => "home".to_string(),
        (EntityKind::BinarySensor, "off") | (_, "away" | "not_home") => "away".to_string(),
        (EntityKind::Sensor, z) => zones.iter().find(|zone| zone.name.eq_ignore_ascii_case(z)).map(|zone| zone.name.clone())?,
        _ => return None,
    };
    // A stationary tracker's "home" is fresh for as long as it holds.
    Some(Report { source: source.into(), ts: s.last_updated, place, coords: None, stationary: true })
}

/// Combine reports into one place. Fresh "home" from a stationary tracker wins (a
/// phone on the home Wi-Fi beats a drifting GPS fix); otherwise the newest report.
pub fn resolve(reports: &[Report], now: i64, stale_ms: i64) -> Option<&Report> {
    let fresh: Vec<&Report> = reports.iter().filter(|r| now - r.ts <= stale_ms || (r.stationary && r.place == "home")).collect();
    fresh.iter().find(|r| r.stationary && r.place == "home").copied().or_else(|| fresh.into_iter().max_by_key(|r| r.ts))
}

fn person_uid(p: &Person) -> String {
    format!("person_{}", p.id)
}

impl Presence {
    pub async fn load(db: &db::Db) -> Result<Self> {
        let config = db::kv_get_json(db, KEY).await?.unwrap_or_default();
        let shared = db::kv_get_json(db, "presence.shared").await?.unwrap_or_default();
        Ok(Self { config: Mutex::new(config), shared: Mutex::new(shared) })
    }

    pub fn config(&self) -> Config {
        self.config.lock().unwrap().clone()
    }

    /// Ids of entities that decide whether anyone is home, for automation conditions.
    pub fn household_sensor(app: &App) -> Option<String> {
        if app.presence.config.lock().unwrap().people.is_empty() {
            return None;
        }
        app.registry.entity_by_unique(INTEGRATION, ANYONE_HOME).map(|e| e.id)
    }
}

/// Make sure every person (and the household sensor) has an entity, and remove
/// entities of people that were deleted.
async fn sync_entities(app: &App, c: &Config) -> Result<()> {
    let mut specs = Vec::new();
    for p in &c.people {
        specs.push(EntitySpec {
            unique_id: person_uid(p),
            kind: EntityKind::Sensor,
            name: p.name.clone(),
            object_id: Some(format!("person_{}", slugify(&p.name))),
            device_unique_id: None,
            icon: Some("users".into()),
            device_class: Some("presence".into()),
            unit: None,
            capabilities: json!({"person": true}),
        });
    }
    if !c.people.is_empty() {
        specs.push(EntitySpec {
            unique_id: ANYONE_HOME.into(),
            kind: EntityKind::BinarySensor,
            name: "Anyone home".into(),
            object_id: Some("anyone_home".into()),
            device_unique_id: None,
            icon: Some("home".into()),
            device_class: Some("presence".into()),
            unit: None,
            capabilities: Value::Null,
        });
    }
    let keep: Vec<String> = specs.iter().map(|s| s.unique_id.clone()).collect();
    if !specs.is_empty() {
        announce(app, INTEGRATION, Announcement { device: None, entities: specs }).await?;
    }
    for e in app.registry.entities().into_iter().filter(|e| e.integration == INTEGRATION && !keep.contains(&e.unique_id)) {
        app.registry.delete_entity(&e.id).await?;
        app.states.remove(&e.id);
    }
    Ok(())
}

/// Work out everyone's place and update their entities.
pub async fn evaluate(app: &App) {
    let c = app.presence.config();
    if c.people.is_empty() {
        return;
    }
    let home = crate::automation::Engine::location(app).await;
    let now = now_ms();
    let stale_ms = c.settings.stale_after_min as i64 * 60_000;
    let shared = app.presence.shared.lock().unwrap().clone();
    let mut anyone = false;
    let mut known = false;
    for p in &c.people {
        let mut reports = Vec::new();
        for t in &p.trackers {
            if let (Some(e), Some(s)) = (app.registry.entity(t), app.states.get(t)) {
                reports.extend(report_from_state(t, e.kind, &s, home, &c.settings, &c.zones));
            }
        }
        if p.share_location {
            if let Some(s) = shared.get(&p.id) {
                reports.push(Report {
                    source: "shared".into(),
                    ts: s.ts,
                    place: zone_for(s.latitude, s.longitude, s.accuracy, home, &c.settings, &c.zones),
                    coords: Some((s.latitude, s.longitude, s.accuracy)),
                    stationary: false,
                });
            }
        }
        let best = resolve(&reports, now, stale_ms);
        let place = best.map(|r| r.place.clone()).unwrap_or_else(|| "unknown".into());
        anyone |= place == "home";
        known |= best.is_some() || c.settings.stale_is_away;
        let mut a = Map::new();
        a.insert("source".into(), best.map(|r| json!(r.source)).unwrap_or(Value::Null));
        a.insert("last_seen".into(), best.map(|r| json!(r.ts)).unwrap_or(Value::Null));
        let coords = best.and_then(|r| r.coords);
        a.insert("latitude".into(), coords.map(|c| json!(c.0)).unwrap_or(Value::Null));
        a.insert("longitude".into(), coords.map(|c| json!(c.1)).unwrap_or(Value::Null));
        a.insert("gps_accuracy".into(), coords.map(|c| json!(c.2)).unwrap_or(Value::Null));
        if let Some(e) = app.registry.entity_by_unique(INTEGRATION, &person_uid(p)) {
            set_if_changed(app, &e.id, json!(place), a);
        }
    }
    if let Some(e) = app.registry.entity_by_unique(INTEGRATION, ANYONE_HOME) {
        // With only stale reports and stale_is_away off, keep the last answer.
        if known || anyone {
            set_if_changed(app, &e.id, json!(if anyone { "on" } else { "off" }), Map::new());
        }
    }
}

fn set_if_changed(app: &App, id: &str, value: Value, attrs: Map<String, Value>) {
    let cur = app.states.get(id);
    let same = cur.as_ref().is_some_and(|s| s.value == value && attrs.iter().all(|(k, v)| s.attributes.get(k).unwrap_or(&Value::Null) == v));
    if !same {
        app.states.set(id, value, Some(attrs), AttrMode::Merge);
    }
}

/// Keep presence up to date: re-evaluate on tracker changes and once a minute (staleness).
pub async fn run(app: Arc<App>) {
    if let Err(e) = sync_entities(&app, &app.presence.config()).await {
        tracing::warn!(error = %e, "presence entities");
    }
    evaluate(&app).await;
    let mut rx = app.bus.subscribe();
    let mut tick = tokio::time::interval(Duration::from_secs(60));
    loop {
        tokio::select! {
            ev = rx.recv() => match ev {
                Ok(Event::State(c)) => {
                    let watched = app.presence.config.lock().unwrap().people.iter().any(|p| p.trackers.contains(&c.entity_id));
                    if watched {
                        evaluate(&app).await;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => evaluate(&app).await,
                Err(_) => break,
                _ => {}
            },
            _ = tick.tick() => evaluate(&app).await,
            _ = app.shutdown.cancelled() => break,
        }
    }
}

async fn store(app: &App, c: Config) -> Result<Config> {
    db::kv_set_json(&app.db, KEY, &c).await?;
    *app.presence.config.lock().unwrap() = c.clone();
    sync_entities(app, &c).await?;
    evaluate(app).await;
    Ok(c)
}

fn new_id(name: &str, taken: &[String]) -> String {
    let base = slugify(name);
    let mut id = base.clone();
    let mut n = 2;
    while taken.contains(&id) {
        id = format!("{base}_{n}");
        n += 1;
    }
    id
}

fn check_person(app: &App, p: &Person) -> Result<()> {
    if p.name.trim().is_empty() || p.name.len() > 64 {
        bail!("name must be 1–64 characters");
    }
    for t in &p.trackers {
        if app.registry.entity(t).is_none() {
            bail!("unknown tracker {t}");
        }
    }
    Ok(())
}

fn check_zone(z: &Zone) -> Result<()> {
    if z.name.trim().is_empty() || z.name.len() > 64 {
        bail!("name must be 1–64 characters");
    }
    if matches!(z.name.to_ascii_lowercase().as_str(), "home" | "away" | "unknown") {
        bail!("{} is reserved", z.name);
    }
    if !(-90.0..=90.0).contains(&z.latitude) || !(-180.0..=180.0).contains(&z.longitude) {
        bail!("latitude/longitude out of range");
    }
    if !(10.0..=50_000.0).contains(&z.radius_m) {
        bail!("radius must be between 10 m and 50 km");
    }
    Ok(())
}

// ---- API ----

pub async fn get_all(State(app): State<AppState>, CurrentUser(u): CurrentUser) -> Json<Value> {
    let c = app.presence.config();
    let people: Vec<Value> = c
        .people
        .iter()
        .map(|p| {
            let e = app.registry.entity_by_unique(INTEGRATION, &person_uid(p));
            let st = e.as_ref().and_then(|e| app.states.get(&e.id));
            json!({
                "id": p.id, "name": p.name, "user_id": p.user_id, "trackers": p.trackers,
                "share_location": p.share_location, "is_me": p.user_id == Some(u.id),
                "entity_id": e.map(|e| e.id),
                "state": st.as_ref().map(|s| s.value.clone()),
                "since": st.as_ref().map(|s| s.last_changed),
                "source": st.as_ref().and_then(|s| s.attributes.get("source").cloned()),
                "last_seen": st.as_ref().and_then(|s| s.attributes.get("last_seen").cloned()),
            })
        })
        .collect();
    let anyone = app.registry.entity_by_unique(INTEGRATION, ANYONE_HOME).and_then(|e| app.states.get(&e.id)).map(|s| s.value == json!("on"));
    Json(json!({"people": people, "zones": c.zones, "settings": c.settings, "anyone_home": anyone}))
}

#[derive(Deserialize)]
pub struct PersonInput {
    name: String,
    #[serde(default)]
    user_id: Option<i64>,
    #[serde(default)]
    trackers: Vec<String>,
}

pub async fn create_person(State(app): State<AppState>, _a: Admin, Json(i): Json<PersonInput>) -> ApiResult<Json<Person>> {
    let mut c = app.presence.config();
    let id = new_id(&i.name, &c.people.iter().map(|p| p.id.clone()).collect::<Vec<_>>());
    let p = Person { id, name: i.name.trim().into(), user_id: i.user_id, trackers: i.trackers, share_location: false };
    check_person(&app, &p).map_err(|e| ApiError::bad_request(e.to_string()))?;
    c.people.push(p.clone());
    store(&app, c).await?;
    Ok(Json(p))
}

pub async fn update_person(State(app): State<AppState>, _a: Admin, Path(id): Path<String>, Json(i): Json<PersonInput>) -> ApiResult<Json<Person>> {
    let mut c = app.presence.config();
    let p = c.people.iter_mut().find(|p| p.id == id).ok_or_else(|| ApiError::not_found("no such person"))?;
    // Changing whose account this is withdraws the location consent.
    if p.user_id != i.user_id {
        p.share_location = false;
    }
    p.name = i.name.trim().into();
    p.user_id = i.user_id;
    p.trackers = i.trackers;
    let out = p.clone();
    check_person(&app, &out).map_err(|e| ApiError::bad_request(e.to_string()))?;
    store(&app, c).await?;
    Ok(Json(out))
}

pub async fn delete_person(State(app): State<AppState>, _a: Admin, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let mut c = app.presence.config();
    let before = c.people.len();
    c.people.retain(|p| p.id != id);
    if c.people.len() == before {
        return Err(ApiError::not_found("no such person"));
    }
    app.presence.shared.lock().unwrap().remove(&id);
    store(&app, c).await?;
    Ok(Json(json!({"deleted": id})))
}

#[derive(Deserialize)]
pub struct ZoneInput {
    name: String,
    latitude: f64,
    longitude: f64,
    radius_m: f64,
}

pub async fn create_zone(State(app): State<AppState>, _a: Admin, Json(i): Json<ZoneInput>) -> ApiResult<Json<Zone>> {
    let mut c = app.presence.config();
    let id = new_id(&i.name, &c.zones.iter().map(|z| z.id.clone()).collect::<Vec<_>>());
    let z = Zone { id, name: i.name.trim().into(), latitude: i.latitude, longitude: i.longitude, radius_m: i.radius_m };
    check_zone(&z).map_err(|e| ApiError::bad_request(e.to_string()))?;
    c.zones.push(z.clone());
    store(&app, c).await?;
    Ok(Json(z))
}

pub async fn update_zone(State(app): State<AppState>, _a: Admin, Path(id): Path<String>, Json(i): Json<ZoneInput>) -> ApiResult<Json<Zone>> {
    let mut c = app.presence.config();
    let z = c.zones.iter_mut().find(|z| z.id == id).ok_or_else(|| ApiError::not_found("no such zone"))?;
    *z = Zone { id: id.clone(), name: i.name.trim().into(), latitude: i.latitude, longitude: i.longitude, radius_m: i.radius_m };
    let out = z.clone();
    check_zone(&out).map_err(|e| ApiError::bad_request(e.to_string()))?;
    store(&app, c).await?;
    Ok(Json(out))
}

pub async fn delete_zone(State(app): State<AppState>, _a: Admin, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let mut c = app.presence.config();
    c.zones.retain(|z| z.id != id);
    store(&app, c).await?;
    Ok(Json(json!({"deleted": id})))
}

pub async fn put_settings(State(app): State<AppState>, _a: Admin, Json(s): Json<Settings>) -> ApiResult<Json<Settings>> {
    if !(10.0..=5_000.0).contains(&s.home_radius_m) || !(5..=10_080).contains(&s.stale_after_min) {
        return Err(ApiError::bad_request("home radius must be 10–5000 m and the stale limit 5 min–7 days"));
    }
    let mut c = app.presence.config();
    c.settings = s.clone();
    store(&app, c).await?;
    Ok(Json(s))
}

#[derive(Deserialize)]
pub struct Consent {
    share: bool,
}

/// A person turns sharing of their own location on or off. Only they can.
pub async fn set_sharing(State(app): State<AppState>, CurrentUser(u): CurrentUser, Json(b): Json<Consent>) -> ApiResult<Json<Value>> {
    let mut c = app.presence.config();
    let p = c.people.iter_mut().find(|p| p.user_id == Some(u.id)).ok_or_else(|| ApiError::bad_request("you aren't linked to a person yet; ask an admin"))?;
    p.share_location = b.share;
    let id = p.id.clone();
    if !b.share {
        app.presence.shared.lock().unwrap().remove(&id);
        let shared = app.presence.shared.lock().unwrap().clone();
        db::kv_set_json(&app.db, "presence.shared", &shared).await?;
    }
    store(&app, c).await?;
    Ok(Json(json!({"person": id, "share_location": b.share})))
}

#[derive(Deserialize)]
pub struct LocationInput {
    latitude: f64,
    longitude: f64,
    #[serde(default)]
    accuracy: f64,
}

/// The web app reports the signed-in person's location (only with their consent).
pub async fn report_location(State(app): State<AppState>, CurrentUser(u): CurrentUser, Json(l): Json<LocationInput>) -> ApiResult<Json<Value>> {
    if !(-90.0..=90.0).contains(&l.latitude) || !(-180.0..=180.0).contains(&l.longitude) || !l.accuracy.is_finite() {
        return Err(ApiError::bad_request("invalid location"));
    }
    let c = app.presence.config();
    let p = c
        .people
        .iter()
        .find(|p| p.user_id == Some(u.id) && p.share_location)
        .ok_or_else(|| ApiError::forbidden())?;
    let s = Shared { latitude: l.latitude, longitude: l.longitude, accuracy: l.accuracy.max(0.0), ts: now_ms() };
    let shared = {
        let mut m = app.presence.shared.lock().unwrap();
        m.insert(p.id.clone(), s);
        m.clone()
    };
    db::kv_set_json(&app.db, "presence.shared", &shared).await?;
    evaluate(&app).await;
    let home = crate::automation::Engine::location(&app).await;
    Ok(Json(json!({"place": zone_for(s.latitude, s.longitude, s.accuracy, home, &c.settings, &c.zones)})))
}

/// Create an editable "everyone left" automation: lights off after the last person leaves.
pub async fn away_routine(State(app): State<AppState>, _a: Admin) -> ApiResult<Json<Value>> {
    let Some(sensor) = app.registry.entity_by_unique(INTEGRATION, ANYONE_HOME) else {
        return Err(ApiError::bad_request("add a person first"));
    };
    let lights: Vec<String> = app.registry.entities().into_iter().filter(|e| e.kind == EntityKind::Light).map(|e| e.id).collect();
    let mut actions = vec![];
    if !lights.is_empty() {
        actions.push(json!({"type": "call", "domain": "light", "service": "turn_off", "target": {"entity_id": lights}}));
    }
    actions.push(json!({"type": "notify", "title": "Everyone left", "message": "Hydrogen ran the away routine."}));
    let raw = json!({
        "name": "Away routine",
        "description": "Runs when the last person leaves. Edit the actions to suit your home.",
        "mode": "single",
        "triggers": [{"type": "state", "entity_id": sensor.id, "to": "off", "for_s": 120}],
        "actions": actions,
    });
    let id = app.automations.save(&app, None, raw).await?;
    Ok(Json(json!({"id": id})))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: (f64, f64) = (52.5200, 13.4050);

    fn st(v: Value, attrs: Value, ts: i64) -> EntityState {
        EntityState { value: v, attributes: attrs.as_object().cloned().unwrap_or_default(), last_changed: ts, last_updated: ts }
    }

    #[test]
    fn zones() {
        let s = Settings::default();
        let work = Zone { id: "w".into(), name: "Work".into(), latitude: 52.53, longitude: 13.40, radius_m: 200.0 };
        assert_eq!(zone_for(52.5201, 13.4051, 5.0, Some(HOME), &s, &[]), "home");
        assert_eq!(zone_for(52.5301, 13.4001, 5.0, Some(HOME), &s, &[work.clone()]), "Work");
        assert_eq!(zone_for(48.0, 11.0, 5.0, Some(HOME), &s, &[work]), "away");
        // 150 m off, but 60 m accuracy reaches the 100 m home radius
        assert_eq!(zone_for(52.52135, 13.4050, 60.0, Some(HOME), &s, &[]), "home");
        assert!((distance_m(HOME, (52.5300, 13.4050)) - 1112.0).abs() < 5.0);
    }

    #[test]
    fn tracker_reports() {
        let s = Settings::default();
        let r = report_from_state("binary_sensor.phone", EntityKind::BinarySensor, &st(json!("on"), json!({}), 1), Some(HOME), &s, &[]).unwrap();
        assert_eq!((r.place.as_str(), r.stationary), ("home", true));
        let r = report_from_state("sensor.gps", EntityKind::Sensor, &st(json!("x"), json!({"latitude": 48.0, "longitude": 11.0}), 1), Some(HOME), &s, &[]).unwrap();
        assert_eq!((r.place.as_str(), r.stationary), ("away", false));
        assert!(report_from_state("sensor.t", EntityKind::Sensor, &st(json!("unavailable"), json!({}), 1), None, &s, &[]).is_none());
        assert!(report_from_state("sensor.t", EntityKind::Sensor, &st(json!(21.5), json!({}), 1), None, &s, &[]).is_none());
    }

    #[test]
    fn resolution_and_staleness() {
        let rep = |place: &str, ts: i64, stationary: bool| Report { source: place.into(), ts, place: place.into(), coords: None, stationary };
        // Wi-Fi says home (old but holding), GPS drifted to away more recently: home.
        let r = [rep("home", 0, true), rep("away", 50, false)];
        assert_eq!(resolve(&r, 100, 1000).unwrap().place, "home");
        // Only GPS: the newest fresh one.
        let r = [rep("Work", 10, false), rep("away", 90, false)];
        assert_eq!(resolve(&r, 100, 1000).unwrap().place, "away");
        // Everything stale: nothing.
        assert!(resolve(&[rep("away", 0, false)], 10_000, 1000).is_none());
    }

    #[tokio::test]
    async fn household_follows_people() {
        let app = App::new(crate::Config::default(), crate::db::open_memory().await.unwrap()).await.unwrap();
        let tracker = |uid: &str| Announcement {
            device: None,
            entities: vec![EntitySpec {
                unique_id: uid.into(),
                kind: EntityKind::BinarySensor,
                name: uid.into(),
                object_id: Some(uid.into()),
                device_unique_id: None,
                icon: None,
                device_class: Some("presence".into()),
                unit: None,
                capabilities: Value::Null,
            }],
        };
        announce(&app, "t", tracker("anna_phone")).await.unwrap();
        announce(&app, "t", tracker("ben_phone")).await.unwrap();
        app.states.set("binary_sensor.anna_phone", json!("on"), None, AttrMode::Merge);
        app.states.set("binary_sensor.ben_phone", json!("off"), None, AttrMode::Merge);
        let c = Config {
            people: vec![
                Person { id: "anna".into(), name: "Anna".into(), user_id: None, trackers: vec!["binary_sensor.anna_phone".into()], share_location: false },
                Person { id: "ben".into(), name: "Ben".into(), user_id: None, trackers: vec!["binary_sensor.ben_phone".into()], share_location: false },
            ],
            ..Default::default()
        };
        store(&app, c).await.unwrap();
        assert_eq!(app.states.get("sensor.person_anna").unwrap().value, json!("home"));
        assert_eq!(app.states.get("sensor.person_ben").unwrap().value, json!("away"));
        assert_eq!(app.states.get("binary_sensor.anyone_home").unwrap().value, json!("on"));
        app.states.set("binary_sensor.anna_phone", json!("off"), None, AttrMode::Merge);
        evaluate(&app).await;
        assert_eq!(app.states.get("binary_sensor.anyone_home").unwrap().value, json!("off"));
        assert_eq!(Presence::household_sensor(&app).as_deref(), Some("binary_sensor.anyone_home"));

        // Removing everyone removes the entities.
        store(&app, Config::default()).await.unwrap();
        assert!(app.registry.entity("sensor.person_anna").is_none());
        assert!(app.registry.entity("binary_sensor.anyone_home").is_none());
    }
}
