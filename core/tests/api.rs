//! End-to-end API tests against an in-memory database with the demo integration.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use futures_util::{SinkExt, StreamExt};
use http_body_util::BodyExt;
use hydrogen_core::{api, db, App, Config};
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;
use tower::ServiceExt;

async fn app(demo: bool) -> Arc<App> {
    let config = Config { demo, persist_interval_ms: 50, mqtt: hydrogen_core::config::MqttMode::Disabled, ..Config::default() };
    let app = App::new(config, db::open_memory().await.unwrap()).await.unwrap();
    app.start().await.unwrap();
    app
}

struct Resp {
    status: StatusCode,
    cookie: Option<String>,
    body: Value,
}

async fn req(app: &Arc<App>, method: &str, path: &str, auth: Option<&str>, body: Option<Value>) -> Resp {
    let mut b = Request::builder().method(method).uri(path);
    if let Some(a) = auth {
        b = if !a.contains('=') { b.header(header::AUTHORIZATION, format!("Bearer {a}")) } else { b.header(header::COOKIE, a) };
    }
    let r = match body {
        Some(v) => b.header(header::CONTENT_TYPE, "application/json").body(Body::from(v.to_string())).unwrap(),
        None => b.body(Body::empty()).unwrap(),
    };
    let res = api::router(app.clone()).oneshot(r).await.unwrap();
    let status = res.status();
    let cookie = res
        .headers()
        .get(header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.split(';').next().unwrap().to_string());
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    Resp { status, cookie, body }
}

async fn onboard(app: &Arc<App>) -> String {
    let r = req(app, "POST", "/api/onboarding/user", None, Some(json!({"username": "admin", "password": "hunter2hunter2"}))).await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.body);
    r.cookie.expect("session cookie")
}

#[tokio::test]
async fn onboarding_and_auth_flow() {
    let app = app(false).await;
    let r = req(&app, "GET", "/api/onboarding", None, None).await;
    assert_eq!(r.body["user_created"], false);

    // Protected endpoints need a session.
    assert_eq!(req(&app, "GET", "/api/bootstrap", None, None).await.status, StatusCode::UNAUTHORIZED);

    let cookie = onboard(&app).await;
    // Second onboarding user is refused.
    let r = req(&app, "POST", "/api/onboarding/user", None, Some(json!({"username": "eve", "password": "hunter2hunter2"}))).await;
    assert_eq!(r.status, StatusCode::CONFLICT);

    let r = req(&app, "GET", "/api/auth/me", Some(&cookie), None).await;
    assert_eq!(r.body["username"], "admin");
    assert_eq!(r.body["is_admin"], true);

    let r = req(&app, "PUT", "/api/config/location", Some(&cookie), Some(json!({"name": "Home", "latitude": 52.52, "longitude": 13.4}))).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(req(&app, "POST", "/api/onboarding/complete", Some(&cookie), None).await.status, StatusCode::NO_CONTENT);
    let r = req(&app, "GET", "/api/onboarding", None, None).await;
    assert_eq!(r.body, json!({"user_created": true, "location_set": true, "done": true}));

    // Login + API token.
    let r = req(&app, "POST", "/api/auth/login", None, Some(json!({"username": "admin", "password": "nope"}))).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    let r = req(&app, "POST", "/api/auth/login", None, Some(json!({"username": "admin", "password": "hunter2hunter2"}))).await;
    assert_eq!(r.status, StatusCode::OK);
    let r = req(&app, "POST", "/api/auth/tokens", Some(&cookie), Some(json!({"name": "script"}))).await;
    let token = r.body["token"].as_str().unwrap().to_string();
    assert_eq!(req(&app, "GET", "/api/states", Some(&token), None).await.status, StatusCode::OK);

    // Non-admins can read but not change the registry.
    req(&app, "POST", "/api/users", Some(&cookie), Some(json!({"username": "kid", "password": "kidkidkid1"}))).await;
    let kid = req(&app, "POST", "/api/auth/login", None, Some(json!({"username": "kid", "password": "kidkidkid1"}))).await.cookie.unwrap();
    assert_eq!(req(&app, "GET", "/api/areas", Some(&kid), None).await.status, StatusCode::OK);
    assert_eq!(req(&app, "POST", "/api/areas", Some(&kid), Some(json!({"name": "Den"}))).await.status, StatusCode::FORBIDDEN);

    let r = req(&app, "POST", "/api/auth/logout", Some(&cookie), None).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert_eq!(req(&app, "GET", "/api/auth/me", Some(&cookie), None).await.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn registry_and_services() {
    let app = app(true).await;
    let cookie = onboard(&app).await;

    let r = req(&app, "GET", "/api/bootstrap", Some(&cookie), None).await;
    let areas: Vec<&str> = r.body["areas"].as_array().unwrap().iter().map(|a| a["id"].as_str().unwrap()).collect();
    assert!(areas.contains(&"living_room") && areas.contains(&"hallway"));
    assert_eq!(r.body["states"]["light.hallway_hallway_lights"]["v"], "off");
    let e = r.body["entities"].as_array().unwrap().iter().find(|e| e["id"] == "light.hallway_hallway_lights").unwrap();
    assert_eq!(e["area"], "hallway");

    // Turn a light on with a brightness percentage.
    let r = req(&app, "POST", "/api/services/light/turn_on", Some(&cookie), Some(json!({"entity_id": "light.hallway_hallway_lights", "data": {"brightness_pct": 100}}))).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    let s = app.states.get("light.hallway_hallway_lights").unwrap();
    assert_eq!(s.value, json!("on"));
    assert_eq!(s.attributes["brightness"], json!(255));

    // Toggle resolves against current state.
    req(&app, "POST", "/api/services/light/toggle", Some(&cookie), Some(json!({"entity_id": "light.hallway_hallway_lights"}))).await;
    assert_eq!(app.states.get("light.hallway_hallway_lights").unwrap().value, json!("off"));

    // Area targets only hit entities of the domain's kind.
    let r = req(&app, "POST", "/api/services/light/turn_on", Some(&cookie), Some(json!({"area_id": "living_room"}))).await;
    assert_eq!(r.body["results"].as_array().unwrap().len(), 2);

    // Wrong kind / unknown service / unknown entity.
    let r = req(&app, "POST", "/api/services/light/turn_on", Some(&cookie), Some(json!({"entity_id": "lock.hallway_front_door"}))).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    let r = req(&app, "POST", "/api/services/light/explode", Some(&cookie), Some(json!({"entity_id": "light.hallway_hallway_lights"}))).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    let r = req(&app, "POST", "/api/services/light/turn_on", Some(&cookie), Some(json!({"entity_id": "light.nope"}))).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);

    // Move an entity to a new room.
    let r = req(&app, "POST", "/api/areas", Some(&cookie), Some(json!({"name": "Office"}))).await;
    assert_eq!(r.body["id"], "office");
    let r = req(&app, "PATCH", "/api/entities/light.bedroom_bedside_lamp", Some(&cookie), Some(json!({"area_id": "office", "name": "Desk Lamp"}))).await;
    assert_eq!(r.body["area"], "office");
    assert_eq!(r.body["name"], "Desk Lamp");

    // History records value changes.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let r = req(&app, "GET", "/api/history/light.hallway_hallway_lights", Some(&cookie), None).await;
    assert_eq!(r.body["resolution"], "raw");
    let values: Vec<&Value> = r.body["points"].as_array().unwrap().iter().map(|p| &p[1]).collect();
    assert_eq!(values, vec![&json!("off"), &json!("on"), &json!("off")]);

    let r = req(&app, "GET", "/metrics", None, None).await;
    assert_eq!(r.status, StatusCode::OK);
}

#[tokio::test]
async fn websocket_pushes_diffs_and_accepts_calls() {
    let app = app(true).await;
    let cookie = onboard(&app).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = api::router(app.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

    let mut rq = format!("ws://{addr}/api/ws").into_client_request().unwrap();
    rq.headers_mut().insert("cookie", cookie.parse().unwrap());
    let (mut ws, _) = tokio_tungstenite::connect_async(rq).await.unwrap();

    async fn next(ws: &mut (impl StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin)) -> Value {
        loop {
            let m = tokio::time::timeout(Duration::from_secs(3), ws.next()).await.expect("ws timeout").unwrap().unwrap();
            if let Message::Text(t) = m {
                return serde_json::from_str(&t).unwrap();
            }
        }
    }

    assert_eq!(next(&mut ws).await["t"], "hello");
    let snap = next(&mut ws).await;
    assert_eq!(snap["t"], "snapshot");
    assert_eq!(snap["states"]["lock.hallway_front_door"]["v"], "locked");

    ws.send(Message::Text(
        json!({"t": "call", "id": 7, "domain": "lock", "service": "unlock", "target": {"entity_id": "lock.hallway_front_door"}}).to_string().into(),
    ))
    .await
    .unwrap();

    let (mut got_result, mut got_diff) = (false, false);
    while !(got_result && got_diff) {
        let m = next(&mut ws).await;
        match m["t"].as_str().unwrap() {
            "result" => {
                assert_eq!(m["id"], 7);
                assert_eq!(m["ok"], true);
                got_result = true;
            }
            "s" => {
                if let Some(d) = m["d"].get("lock.hallway_front_door") {
                    // A diff, not a full state: unchanged attributes are not resent.
                    assert_eq!(d["v"], "unlocked");
                    assert!(d.get("a").is_none());
                    got_diff = true;
                }
            }
            _ => {}
        }
    }

    // Unauthenticated sockets are refused.
    assert!(tokio_tungstenite::connect_async(format!("ws://{addr}/api/ws")).await.is_err());
}

#[test]
fn openapi_documents_every_route() {
    let spec: Value = serde_json::from_str(api::OPENAPI).unwrap();
    let paths = spec["paths"].as_object().unwrap();
    let src = include_str!("../src/api/mod.rs");
    let mut missing = vec![];
    for line in src.lines() {
        let Some(rest) = line.trim().strip_prefix(".route(\"") else { continue };
        let route = &rest[..rest.find('"').unwrap()];
        let full = if route == "/metrics" { route.to_string() } else { format!("/api{route}") };
        if !paths.contains_key(&full) {
            missing.push(full);
        }
    }
    assert!(missing.is_empty(), "routes missing from docs/openapi.json: {missing:?}");
}

#[tokio::test]
async fn marketplace_requires_admin_and_current_catalog() {
    let app = app(false).await;
    assert_eq!(req(&app, "GET", "/api/marketplace", None, None).await.status, StatusCode::UNAUTHORIZED);
    if std::env::var_os("H2_MARKETPLACE_REPO").is_some() {
        return;
    }
    let cookie = onboard(&app).await;
    let catalog = req(&app, "GET", "/api/marketplace", Some(&cookie), None).await;
    assert_eq!(catalog.status, StatusCode::OK);
    assert!(catalog.body["items"].as_array().unwrap().iter().any(|i| i["id"] == "uptime"));
    let stale = req(&app, "POST", "/api/marketplace/uptime", Some(&cookie), Some(json!({"digest": "stale"}))).await;
    assert_eq!(stale.status, StatusCode::BAD_REQUEST);
    app.shutdown.trigger();
}
