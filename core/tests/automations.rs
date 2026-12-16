//! Automation engine end to end, on the demo home.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use http_body_util::BodyExt;
use hydrogen_core::config::MqttMode;
use hydrogen_core::integration::{report_state, StateReport};
use hydrogen_core::{api, db, App, Config};
use serde_json::{json, Value};
use tower::ServiceExt;

const MOTION: &str = "binary_sensor.hallway_motion";
const HALL: &str = "light.hallway_hallway_lights";

async fn setup() -> (Arc<App>, String) {
    let config = Config { demo: true, mqtt: MqttMode::Disabled, persist_interval_ms: 50, ..Config::default() };
    let app = App::new(config, db::open_memory().await.unwrap()).await.unwrap();
    app.start().await.unwrap();
    let (s, _, body) = call(&app, "POST", "/api/onboarding/user", None, Some(json!({"username": "a", "password": "password1"}))).await;
    assert_eq!(s, StatusCode::CREATED, "{body}");
    let cookie = LAST_COOKIE.with(|c| c.borrow().clone()).unwrap();
    (app, cookie)
}

thread_local! {
    static LAST_COOKIE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

async fn call(app: &Arc<App>, method: &str, path: &str, cookie: Option<&str>, body: Option<Value>) -> (StatusCode, Option<String>, Value) {
    let mut b = Request::builder().method(method).uri(path);
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    let req = match body {
        Some(v) => b.header(header::CONTENT_TYPE, "application/json").body(Body::from(v.to_string())).unwrap(),
        None => b.body(Body::empty()).unwrap(),
    };
    let res = api::router(app.clone()).oneshot(req).await.unwrap();
    let status = res.status();
    let cookie = res.headers().get(header::SET_COOKIE).map(|v| v.to_str().unwrap().split(';').next().unwrap().to_string());
    if cookie.is_some() {
        LAST_COOKIE.with(|c| *c.borrow_mut() = cookie.clone());
    }
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (status, cookie, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

fn motion(app: &App, on: bool) {
    report_state(app, "demo", "h_motion", StateReport { value: json!(on), attributes: None, replace: false }).unwrap();
}

fn value(app: &App, id: &str) -> Value {
    app.states.get(id).unwrap().value.clone()
}

async fn wait_until(what: &str, mut f: impl FnMut() -> bool) {
    for _ in 0..200 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("timed out waiting for {what}");
}

async fn traces(app: &Arc<App>, cookie: &str, id: &str) -> Vec<Value> {
    call(app, "GET", &format!("/api/automations/{id}/traces"), Some(cookie), None).await.2.as_array().unwrap().clone()
}

#[tokio::test]
async fn motion_light_turns_on_then_off_and_restarts() {
    let (app, c) = setup().await;
    let cfg = json!({
        "name": "Hallway motion light",
        "mode": "restart",
        "triggers": [{"type": "state", "entity_id": MOTION, "to": "on"}],
        "actions": [
            {"type": "call", "domain": "light", "service": "turn_on", "target": {"entity_id": HALL}, "data": {"brightness_pct": 40}},
            {"type": "wait", "entity_id": MOTION, "state": "off", "for_s": 1, "timeout_s": 30},
            {"type": "call", "domain": "light", "service": "turn_off", "target": {"entity_id": HALL}}
        ]
    });
    let (s, _, body) = call(&app, "POST", "/api/automations", Some(&c), Some(cfg)).await;
    assert_eq!(s, StatusCode::CREATED, "{body}");
    let id = body["id"].as_str().unwrap().to_string();
    assert_eq!(id, "hallway_motion_light");

    motion(&app, true);
    wait_until("light on", || value(&app, HALL) == "on").await;
    assert_eq!(app.states.get(HALL).unwrap().attributes["brightness"], json!(102));

    // Motion stops briefly, then returns: restart mode cancels the waiting run.
    motion(&app, false);
    tokio::time::sleep(Duration::from_millis(300)).await;
    motion(&app, true);
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert_eq!(value(&app, HALL), "on", "light must stay on while there is motion");

    motion(&app, false);
    wait_until("light off", || value(&app, HALL) == "off").await;

    let t = traces(&app, &c, &id).await;
    assert_eq!(t[0]["outcome"], "ok");
    assert_eq!(t[0]["steps"].as_array().unwrap().len(), 3);
    assert_eq!(t[1]["outcome"], "cancelled");
}

#[tokio::test]
async fn conditions_skip_runs() {
    let (app, c) = setup().await;
    let cfg = json!({
        "name": "Only when locked",
        "triggers": [{"type": "state", "entity_id": MOTION, "to": "on"}],
        "conditions": [{"type": "state", "entity_id": "lock.hallway_front_door", "state": "locked"}],
        "actions": [{"type": "call", "domain": "light", "service": "turn_on", "target": {"entity_id": HALL}}]
    });
    let id = call(&app, "POST", "/api/automations", Some(&c), Some(cfg)).await.2["id"].as_str().unwrap().to_string();
    call(&app, "POST", "/api/services/lock/unlock", Some(&c), Some(json!({"entity_id": "lock.hallway_front_door"}))).await;
    motion(&app, true);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(value(&app, HALL), "off");
    let t = traces(&app, &c, &id).await;
    assert_eq!((t[0]["outcome"].as_str(), t[0]["error"].as_str()), (Some("skipped"), Some("conditions not met")));

    // Running by hand can skip conditions.
    let (s, _, _) = call(&app, "POST", &format!("/api/automations/{id}/run"), Some(&c), Some(json!({"skip_conditions": true}))).await;
    assert_eq!(s, StatusCode::ACCEPTED);
    wait_until("manual run", || value(&app, HALL) == "on").await;
}

#[tokio::test]
async fn state_must_hold_for_duration() {
    let (app, c) = setup().await;
    let cfg = json!({
        "name": "Door left open",
        "triggers": [{"type": "state", "entity_id": "binary_sensor.kitchen_window", "to": "on", "for_s": 1}],
        "actions": [{"type": "notify", "title": "Kitchen", "message": "The window has been open a while"}]
    });
    call(&app, "POST", "/api/automations", Some(&c), Some(cfg)).await;
    let set = |on: bool| report_state(&app, "demo", "k_window", StateReport { value: json!(on), attributes: None, replace: false }).unwrap();

    set(true);
    tokio::time::sleep(Duration::from_millis(400)).await;
    set(false); // closed again before the second was up
    tokio::time::sleep(Duration::from_millis(900)).await;
    assert!(call(&app, "GET", "/api/notifications", Some(&c), None).await.2.as_array().unwrap().is_empty());

    set(true);
    tokio::time::sleep(Duration::from_millis(1300)).await;
    let n = call(&app, "GET", "/api/notifications", Some(&c), None).await.2;
    assert_eq!(n[0]["message"], "The window has been open a while");
    assert_eq!(n[0]["source"], "Door left open");
}

#[tokio::test]
async fn webhook_runs_lua() {
    let (app, c) = setup().await;
    let cfg = json!({
        "name": "Coffee webhook",
        "triggers": [{"type": "webhook", "id": "make-coffee-7f3a"}],
        "actions": [{"type": "lua", "code": r#"
            if h2.trigger.data.strength == "strong" then
                h2.call("switch.turn_on", {entity_id = "switch.kitchen_coffee_machine"})
                h2.notify("Coffee is on (" .. h2.state("sensor.kitchen_temperature") .. "° in the kitchen)")
            end
        "#}]
    });
    let (s, _, b) = call(&app, "POST", "/api/automations", Some(&c), Some(cfg)).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    // No session needed: the hook id is the secret.
    let (s, _, _) = call(&app, "POST", "/api/webhook/make-coffee-7f3a", None, Some(json!({"strength": "strong"}))).await;
    assert_eq!(s, StatusCode::ACCEPTED);
    wait_until("coffee", || value(&app, "switch.kitchen_coffee_machine") == "on").await;
    let (s, _, _) = call(&app, "POST", "/api/webhook/unknown-hook-1", None, None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn scenes_snapshot_and_apply() {
    let (app, c) = setup().await;
    let (s, _, scene) = call(&app, "POST", "/api/scenes", Some(&c), Some(json!({"name": "Movie night", "entity_ids": ["light.living_room_ceiling", "cover.living_room_blinds"]}))).await;
    assert_eq!(s, StatusCode::CREATED, "{scene}");
    assert_eq!(scene["id"], "movie_night");
    assert_eq!(scene["entities"]["light.living_room_ceiling"]["a"]["color_temp_k"], 2700);

    call(&app, "POST", "/api/services/light/turn_off", Some(&c), Some(json!({"entity_id": "light.living_room_ceiling"}))).await;
    call(&app, "POST", "/api/services/cover/close", Some(&c), Some(json!({"entity_id": "cover.living_room_blinds"}))).await;
    assert_eq!(value(&app, "cover.living_room_blinds"), "closed");

    // Applied from an automation, as an action.
    let cfg = json!({"name": "Movie", "triggers": [{"type": "webhook", "id": "movie-time-123"}], "actions": [{"type": "scene", "scene_id": "movie_night"}]});
    call(&app, "POST", "/api/automations", Some(&c), Some(cfg)).await;
    call(&app, "POST", "/api/webhook/movie-time-123", None, None).await;
    wait_until("scene applied", || value(&app, "cover.living_room_blinds") == "open" && value(&app, "light.living_room_ceiling") == "on").await;
    assert_eq!(app.states.get("light.living_room_ceiling").unwrap().attributes["brightness"], json!(180));

    let (s, _, _) = call(&app, "POST", "/api/scenes", Some(&c), Some(json!({"name": "Bad", "entity_ids": ["sensor.kitchen_temperature"]}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn configs_round_trip_verbatim() {
    let (app, c) = setup().await;
    // Unusual key order and an extra field the engine doesn't know about.
    let cfg = json!({
        "triggers": [{"entity_id": MOTION, "type": "state", "to": "on"}],
        "name": "Order matters",
        "ui": {"collapsed": true, "color": "teal"},
        "actions": [{"data": {}, "type": "call", "service": "turn_on", "domain": "light", "target": {"entity_id": [HALL]}}]
    });
    let id = call(&app, "POST", "/api/automations", Some(&c), Some(cfg.clone())).await.2["id"].as_str().unwrap().to_string();
    let got = call(&app, "GET", &format!("/api/automations/{id}"), Some(&c), None).await.2["config"].clone();
    let mut want = cfg.clone();
    want["id"] = json!(id);
    assert_eq!(serde_json::to_string(&got).unwrap(), serde_json::to_string(&want).unwrap());

    // Validation reports problems without saving.
    let v = call(&app, "POST", "/api/automations/validate", Some(&c), Some(json!({"name": "x", "triggers": [{"type": "time", "at": "7"}], "actions": []}))).await.2;
    assert_eq!(v["ok"], false);
    assert!(v["error"].as_str().unwrap().contains("HH:MM"));
    let (s, _, _) = call(&app, "POST", "/api/automations", Some(&c), Some(json!({"name": "no triggers", "triggers": [], "actions": []}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // Disabled automations don't run.
    let mut off = want.clone();
    off["enabled"] = json!(false);
    call(&app, "PUT", &format!("/api/automations/{id}"), Some(&c), Some(off)).await;
    motion(&app, true);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(value(&app, HALL), "off");
    assert_eq!(call(&app, "DELETE", &format!("/api/automations/{id}"), Some(&c), None).await.0, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn backup_round_trip() {
    // A file database: SQLite would write VACUUM INTO of an in-memory database to memory too.
    let data = std::env::temp_dir().join(format!("h2-backup-src-{}", std::process::id()));
    std::fs::create_dir_all(&data).unwrap();
    let config = Config { data_dir: data.clone(), mqtt: MqttMode::Disabled, ..Config::default() };
    let app = App::new(config, db::open(&data.join("hydrogen.db")).await.unwrap()).await.unwrap();
    app.start().await.unwrap();
    call(&app, "POST", "/api/onboarding/user", None, Some(json!({"username": "a", "password": "password1"}))).await;
    let c = LAST_COOKIE.with(|c| c.borrow().clone()).unwrap();
    call(&app, "POST", "/api/areas", Some(&c), Some(json!({"name": "Attic"}))).await;
    let req = Request::builder().uri("/api/backup").header(header::COOKIE, &c).body(Body::empty()).unwrap();
    let res = api::router(app.clone()).oneshot(req).await.unwrap();
    let status = res.status();
    let archive = res.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&archive));

    let dir = std::env::temp_dir().join(format!("h2-restore-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    hydrogen_core::backup::stage(&dir, &archive).unwrap();
    assert!(hydrogen_core::backup::apply_staged(&dir).unwrap());
    let restored = db::open(&dir.join("hydrogen.db")).await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM areas WHERE id = 'attic'").fetch_one(&restored).await.unwrap();
    assert_eq!(n, 1);
    restored.close().await;
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::remove_dir_all(&data).ok();

    // Only admins can export.
    let (s, _, _) = call(&app, "GET", "/api/backup", None, None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}
