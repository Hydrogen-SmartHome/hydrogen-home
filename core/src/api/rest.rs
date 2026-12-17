use std::collections::BTreeMap;
use std::net::SocketAddr;

use axum::extract::{ConnectInfo, FromRequestParts, Path, Query, State};
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{session_cookie, Admin, ApiError, ApiResult, AppState, CurrentUser};
use crate::auth::{User, SESSION_COOKIE, SESSION_TTL_MS};
use crate::db;
use crate::history::{self, Resolution};
use crate::model::{Entity, EntityKind};
use crate::registry::{AreaInput, DevicePatch, EntityPatch, FloorInput};
use crate::services::{self, Target};
use crate::state::diff;
use crate::util::now_ms;

// ---- system ----

pub async fn health(State(app): State<AppState>) -> Json<Value> {
    Json(json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        "uptime_s": app.started.elapsed().as_secs(),
    }))
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct Location {
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
    #[serde(default)]
    pub elevation: f64,
    #[serde(default)]
    pub timezone: Option<String>,
    #[serde(default = "metric")]
    pub unit_system: String,
}

fn metric() -> String {
    "metric".into()
}

pub async fn location(app: &AppState) -> ApiResult<Option<Location>> {
    Ok(db::kv_get_json(&app.db, "config.location").await?)
}

async fn onboarding_done(app: &AppState) -> ApiResult<bool> {
    Ok(db::kv_get(&app.db, "onboarding.done").await?.is_some())
}

pub async fn get_config(State(app): State<AppState>, _u: CurrentUser) -> ApiResult<Json<Value>> {
    Ok(Json(json!({
        "location": location(&app).await?,
        "onboarded": onboarding_done(&app).await?,
        "version": env!("CARGO_PKG_VERSION"),
    })))
}

pub async fn set_location(State(app): State<AppState>, _a: Admin, Json(loc): Json<Location>) -> ApiResult<Json<Location>> {
    if !(-90.0..=90.0).contains(&loc.latitude) || !(-180.0..=180.0).contains(&loc.longitude) {
        return Err(ApiError::bad_request("latitude/longitude out of range"));
    }
    if loc.unit_system != "metric" && loc.unit_system != "imperial" {
        return Err(ApiError::bad_request("unit_system must be metric or imperial"));
    }
    db::kv_set_json(&app.db, "config.location", &loc).await?;
    Ok(Json(loc))
}

// ---- onboarding & auth ----

pub async fn onboarding_status(State(app): State<AppState>) -> ApiResult<Json<Value>> {
    let users = app.auth.user_count().await?;
    Ok(Json(json!({
        "user_created": users > 0,
        "location_set": location(&app).await?.is_some(),
        "done": onboarding_done(&app).await?,
    })))
}

#[derive(Deserialize)]
pub struct NewUser {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub is_admin: bool,
}

fn session_response(token: &str, body: Value, status: StatusCode) -> Response {
    let cookie = format!(
        "{SESSION_COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={}",
        SESSION_TTL_MS / 1000
    );
    let mut res = (status, Json(body)).into_response();
    if let Ok(v) = HeaderValue::from_str(&cookie) {
        res.headers_mut().insert(header::SET_COOKIE, v);
    }
    res
}

/// Create the first (admin) user. Only allowed while no users exist.
pub async fn onboarding_user(State(app): State<AppState>, Json(nu): Json<NewUser>) -> ApiResult<Response> {
    if app.auth.user_count().await? > 0 {
        return Err(ApiError(StatusCode::CONFLICT, "onboarding already has a user".into()));
    }
    let user = app.auth.create_user(&nu.username, &nu.display_name, &nu.password, true).await?;
    let token = app.auth.create_session(user.id).await?;
    Ok(session_response(&token, json!({ "user": user }), StatusCode::CREATED))
}

pub async fn onboarding_complete(State(app): State<AppState>, _a: Admin) -> ApiResult<StatusCode> {
    db::kv_set(&app.db, "onboarding.done", &now_ms().to_string()).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct LoginBody {
    pub username: String,
    pub password: String,
}

/// The peer address, when the server was started with connect info.
pub struct ClientAddr(Option<SocketAddr>);

impl<S: Send + Sync> FromRequestParts<S> for ClientAddr {
    type Rejection = std::convert::Infallible;
    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        Ok(ClientAddr(parts.extensions.get::<ConnectInfo<SocketAddr>>().map(|c| c.0)))
    }
}

fn client_key(headers: &HeaderMap, addr: Option<SocketAddr>) -> String {
    // Trust X-Forwarded-For only from a reverse proxy on the same host.
    let from_proxy = addr.map_or(true, |a| a.ip().is_loopback());
    let forwarded = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .map(|s| s.trim().to_string());
    match (from_proxy, forwarded, addr) {
        (true, Some(f), _) => f,
        (_, _, Some(a)) => a.ip().to_string(),
        _ => "unknown".into(),
    }
}

pub async fn login(
    State(app): State<AppState>,
    ClientAddr(addr): ClientAddr,
    headers: HeaderMap,
    Json(b): Json<LoginBody>,
) -> ApiResult<Response> {
    let key = client_key(&headers, addr);
    if app.login_limiter.blocked(&key) {
        return Err(ApiError(StatusCode::TOO_MANY_REQUESTS, "too many attempts, try again in a few minutes".into()));
    }
    match app.auth.login(&b.username, &b.password).await? {
        Some((token, user)) => {
            app.login_limiter.reset(&key);
            Ok(session_response(&token, json!({ "user": user }), StatusCode::OK))
        }
        None => {
            app.login_limiter.fail(&key);
            Err(ApiError(StatusCode::UNAUTHORIZED, "wrong username or password".into()))
        }
    }
}

pub async fn logout(State(app): State<AppState>, headers: HeaderMap) -> ApiResult<Response> {
    if let Some(t) = session_cookie(&headers) {
        app.auth.logout(&t).await?;
    }
    let mut res = StatusCode::NO_CONTENT.into_response();
    res.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_static("h2_session=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0"),
    );
    Ok(res)
}

pub async fn me(CurrentUser(u): CurrentUser) -> Json<User> {
    Json(u)
}

#[derive(Deserialize)]
pub struct PasswordBody {
    pub current: String,
    pub new: String,
}

pub async fn change_password(State(app): State<AppState>, CurrentUser(u): CurrentUser, Json(b): Json<PasswordBody>) -> ApiResult<StatusCode> {
    if app.auth.change_password(u.id, &b.current, &b.new).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError(StatusCode::FORBIDDEN, "current password is wrong".into()))
    }
}

pub async fn list_tokens(State(app): State<AppState>, CurrentUser(u): CurrentUser) -> ApiResult<Json<Value>> {
    Ok(Json(json!(app.auth.tokens(u.id).await?)))
}

#[derive(Deserialize)]
pub struct TokenBody {
    pub name: String,
}

pub async fn create_token(State(app): State<AppState>, CurrentUser(u): CurrentUser, Json(b): Json<TokenBody>) -> ApiResult<(StatusCode, Json<Value>)> {
    let (meta, token) = app.auth.create_token(u.id, &b.name).await?;
    Ok((StatusCode::CREATED, Json(json!({ "token": token, "meta": meta }))))
}

pub async fn delete_token(State(app): State<AppState>, CurrentUser(u): CurrentUser, Path(id): Path<i64>) -> ApiResult<StatusCode> {
    if app.auth.delete_token(u.id, id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("no such token"))
    }
}

pub async fn list_users(State(app): State<AppState>, _a: Admin) -> ApiResult<Json<Vec<User>>> {
    Ok(Json(app.auth.users().await?))
}

pub async fn create_user(State(app): State<AppState>, _a: Admin, Json(nu): Json<NewUser>) -> ApiResult<(StatusCode, Json<User>)> {
    let u = app.auth.create_user(&nu.username, &nu.display_name, &nu.password, nu.is_admin).await?;
    Ok((StatusCode::CREATED, Json(u)))
}

// ---- registry & state ----

/// An entity as served by the API: registry fields plus its effective area.
#[derive(Serialize)]
pub struct EntityView {
    #[serde(flatten)]
    pub entity: Entity,
    /// Effective area (own, else the device's).
    pub area: Option<String>,
}

pub fn entity_view(app: &AppState, e: Entity) -> EntityView {
    let area = app.registry.entity_area(&e);
    EntityView { entity: e, area }
}

fn states_map(app: &AppState) -> BTreeMap<String, Value> {
    app.states.all().into_iter().map(|(id, s)| (id, diff(None, &s))).collect()
}

fn services_map() -> BTreeMap<&'static str, &'static [&'static str]> {
    EntityKind::ALL.iter().map(|k| (k.as_str(), k.services())).collect()
}

/// Everything the UI needs on first load, in one request.
pub async fn bootstrap(State(app): State<AppState>, CurrentUser(u): CurrentUser) -> ApiResult<Json<Value>> {
    let entities: Vec<EntityView> = app.registry.entities().into_iter().map(|e| entity_view(&app, e)).collect();
    Ok(Json(json!({
        "user": u,
        "config": {
            "location": location(&app).await?,
            "onboarded": onboarding_done(&app).await?,
            "sigenergy": crate::addons::enabled(&app, "sigenergy"),
            "version": env!("CARGO_PKG_VERSION"),
        },
        "floors": app.registry.floors(),
        "areas": app.registry.areas(),
        "devices": app.registry.devices(),
        "entities": entities,
        "states": states_map(&app),
        "services": services_map(),
    })))
}

pub async fn list_states(State(app): State<AppState>, _u: CurrentUser) -> Json<BTreeMap<String, Value>> {
    Json(states_map(&app))
}

pub async fn get_state(State(app): State<AppState>, _u: CurrentUser, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let s = app.states.get(&id).ok_or_else(|| ApiError::not_found("no state for entity"))?;
    Ok(Json(diff(None, &s)))
}

pub async fn list_entities(State(app): State<AppState>, _u: CurrentUser) -> Json<Vec<EntityView>> {
    Json(app.registry.entities().into_iter().map(|e| entity_view(&app, e)).collect())
}

pub async fn get_entity(State(app): State<AppState>, _u: CurrentUser, Path(id): Path<String>) -> ApiResult<Json<EntityView>> {
    let e = app.registry.entity(&id).ok_or_else(|| ApiError::not_found("no such entity"))?;
    Ok(Json(entity_view(&app, e)))
}

pub async fn update_entity(State(app): State<AppState>, _a: Admin, Path(id): Path<String>, Json(p): Json<EntityPatch>) -> ApiResult<Json<EntityView>> {
    if app.registry.entity(&id).is_none() {
        return Err(ApiError::not_found("no such entity"));
    }
    let e = app.registry.update_entity(&id, p).await?;
    Ok(Json(entity_view(&app, e)))
}

pub async fn delete_entity(State(app): State<AppState>, _a: Admin, Path(id): Path<String>) -> ApiResult<StatusCode> {
    if !app.registry.delete_entity(&id).await? {
        return Err(ApiError::not_found("no such entity"));
    }
    app.states.remove(&id);
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_devices(State(app): State<AppState>, _u: CurrentUser) -> Json<Value> {
    Json(json!(app.registry.devices()))
}

pub async fn update_device(State(app): State<AppState>, _a: Admin, Path(id): Path<String>, Json(p): Json<DevicePatch>) -> ApiResult<Json<Value>> {
    if app.registry.device(&id).is_none() {
        return Err(ApiError::not_found("no such device"));
    }
    Ok(Json(json!(app.registry.update_device(&id, p).await?)))
}

pub async fn delete_device(State(app): State<AppState>, _a: Admin, Path(id): Path<String>) -> ApiResult<StatusCode> {
    if app.registry.device(&id).is_none() {
        return Err(ApiError::not_found("no such device"));
    }
    for e in app.registry.delete_device(&id).await? {
        app.states.remove(&e);
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_areas(State(app): State<AppState>, _u: CurrentUser) -> Json<Value> {
    Json(json!(app.registry.areas()))
}

pub async fn create_area(State(app): State<AppState>, _a: Admin, Json(i): Json<AreaInput>) -> ApiResult<(StatusCode, Json<Value>)> {
    if i.name.trim().is_empty() {
        return Err(ApiError::bad_request("name must not be empty"));
    }
    Ok((StatusCode::CREATED, Json(json!(app.registry.create_area(i).await?))))
}

pub async fn update_area(State(app): State<AppState>, _a: Admin, Path(id): Path<String>, Json(i): Json<AreaInput>) -> ApiResult<Json<Value>> {
    if app.registry.area(&id).is_none() {
        return Err(ApiError::not_found("no such area"));
    }
    Ok(Json(json!(app.registry.update_area(&id, i).await?)))
}

pub async fn delete_area(State(app): State<AppState>, _a: Admin, Path(id): Path<String>) -> ApiResult<StatusCode> {
    if app.registry.delete_area(&id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("no such area"))
    }
}

pub async fn list_floors(State(app): State<AppState>, _u: CurrentUser) -> Json<Value> {
    Json(json!(app.registry.floors()))
}

pub async fn create_floor(State(app): State<AppState>, _a: Admin, Json(i): Json<FloorInput>) -> ApiResult<(StatusCode, Json<Value>)> {
    if i.name.trim().is_empty() {
        return Err(ApiError::bad_request("name must not be empty"));
    }
    Ok((StatusCode::CREATED, Json(json!(app.registry.create_floor(i).await?))))
}

pub async fn update_floor(State(app): State<AppState>, _a: Admin, Path(id): Path<String>, Json(i): Json<FloorInput>) -> ApiResult<Json<Value>> {
    if app.registry.floor(&id).is_none() {
        return Err(ApiError::not_found("no such floor"));
    }
    Ok(Json(json!(app.registry.update_floor(&id, i).await?)))
}

pub async fn delete_floor(State(app): State<AppState>, _a: Admin, Path(id): Path<String>) -> ApiResult<StatusCode> {
    if app.registry.delete_floor(&id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("no such floor"))
    }
}

// ---- services ----

pub async fn list_services(_u: CurrentUser) -> Json<Value> {
    Json(json!(services_map()))
}

#[derive(Deserialize, Default)]
pub struct CallBody {
    #[serde(flatten)]
    pub target: Target,
    #[serde(default)]
    pub data: Value,
}

pub async fn call_service(
    State(app): State<AppState>,
    _u: CurrentUser,
    Path((domain, service)): Path<(String, String)>,
    Json(b): Json<CallBody>,
) -> ApiResult<Response> {
    let results = services::call(&app, &domain, &service, &b.target, b.data).await?;
    let status = if results.iter().all(|r| r.ok) { StatusCode::OK } else { StatusCode::MULTI_STATUS };
    Ok((status, Json(json!({ "results": results }))).into_response())
}

// ---- history ----

#[derive(Deserialize)]
pub struct HistoryQuery {
    /// Unix ms; defaults to 24 h ago.
    pub start: Option<i64>,
    /// Unix ms; defaults to now.
    pub end: Option<i64>,
    pub resolution: Option<Resolution>,
}

pub async fn history(State(app): State<AppState>, _u: CurrentUser, Path(id): Path<String>, Query(q): Query<HistoryQuery>) -> ApiResult<Json<history::Series>> {
    let now = now_ms();
    let end = q.end.unwrap_or(now);
    let start = q.start.unwrap_or(end - history::DAY);
    if start > end {
        return Err(ApiError::bad_request("start must be before end"));
    }
    Ok(Json(history::query(&app.db, &id, start, end, q.resolution, now, app.config.retention).await?))
}
