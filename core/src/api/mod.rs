//! HTTP API: REST under /api, WebSocket at /api/ws, metrics at /metrics, UI everywhere else.

mod actions;
mod house;
mod automations;
mod rest;
mod ws;

use std::sync::atomic::Ordering;
use std::sync::Arc;

use axum::extract::{FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use serde_json::json;

use crate::auth::{User, SESSION_COOKIE};
use crate::services::ServiceError;
use crate::App;

pub type AppState = Arc<App>;

/// JSON error response: `{"error": "..."}`.
#[derive(Debug)]
pub struct ApiError(pub StatusCode, pub String);

impl ApiError {
    pub fn bad_request(m: impl Into<String>) -> Self {
        Self(StatusCode::BAD_REQUEST, m.into())
    }
    pub fn not_found(m: impl Into<String>) -> Self {
        Self(StatusCode::NOT_FOUND, m.into())
    }
    pub fn forbidden() -> Self {
        Self(StatusCode::FORBIDDEN, "admin only".into())
    }
    pub fn unauthorized() -> Self {
        Self(StatusCode::UNAUTHORIZED, "not signed in".into())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(e: anyhow::Error) -> Self {
        if e.downcast_ref::<sqlx::Error>().is_some() {
            tracing::error!(error = %e, "database error");
            Self(StatusCode::INTERNAL_SERVER_ERROR, "internal error".into())
        } else {
            Self::bad_request(e.to_string())
        }
    }
}

impl From<ServiceError> for ApiError {
    fn from(e: ServiceError) -> Self {
        let code = match e {
            ServiceError::UnknownEntity(_) => StatusCode::NOT_FOUND,
            ServiceError::Offline(_) => StatusCode::SERVICE_UNAVAILABLE,
            ServiceError::Timeout(_) => StatusCode::GATEWAY_TIMEOUT,
            ServiceError::Failed(_) => StatusCode::BAD_GATEWAY,
            _ => StatusCode::BAD_REQUEST,
        };
        Self(code, e.to_string())
    }
}

pub type ApiResult<T> = Result<T, ApiError>;

/// Find the caller's credential: `Authorization: Bearer <token>` or the session cookie.
pub fn credential(parts: &Parts) -> Option<String> {
    if let Some(v) = parts.headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        if let Some(t) = v.strip_prefix("Bearer ") {
            return Some(t.trim().to_string());
        }
    }
    session_cookie(&parts.headers)
}

pub fn session_cookie(headers: &axum::http::HeaderMap) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|c| c.trim().strip_prefix(SESSION_COOKIE).and_then(|r| r.strip_prefix('=')))
        .map(str::to_string)
}

/// Extractor for an authenticated user.
pub struct CurrentUser(pub User);

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &AppState) -> Result<Self, Self::Rejection> {
        let token = credential(parts).ok_or_else(ApiError::unauthorized)?;
        match app.auth.authenticate(&token).await? {
            Some(u) => Ok(CurrentUser(u)),
            None => Err(ApiError::unauthorized()),
        }
    }
}

/// Extractor that additionally requires an admin.
pub struct Admin(pub User);

impl FromRequestParts<AppState> for Admin {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &AppState) -> Result<Self, Self::Rejection> {
        let CurrentUser(u) = CurrentUser::from_request_parts(parts, app).await?;
        if u.is_admin {
            Ok(Admin(u))
        } else {
            Err(ApiError::forbidden())
        }
    }
}

async fn count_and_harden(State(app): State<AppState>, req: Request, next: Next) -> Response {
    app.metrics.http_requests.fetch_add(1, Ordering::Relaxed);
    let is_api = req.uri().path().starts_with("/api/");
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert("x-frame-options", HeaderValue::from_static("SAMEORIGIN"));
    if is_api {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    res
}

pub const OPENAPI: &str = include_str!("../../../docs/openapi.json");

pub fn router(app: AppState) -> Router {
    let api = Router::new()
        .route("/helpers", post(crate::household::create))
        .route("/helpers/{id}", delete(crate::household::remove))
        .route("/helpers/{id}/{action}", post(crate::household::control))
        .route("/shopping", get(crate::household::shopping).post(crate::household::add))
        .route("/shopping/{id}", put(crate::household::change))
        .route("/marketplace", get(crate::addons::marketplace::catalog))
        .route("/marketplace/{id}", post(crate::addons::marketplace::install))
        .route("/addons", get(crate::addons::list))
        .route("/addons/{id}", put(crate::addons::toggle))
        .route("/health", get(rest::health))
        .route("/house/design", get(house::read).put(house::save))
        .route("/house/{file}", get(house_asset))
        .route("/openapi.json", get(|| async { ([(header::CONTENT_TYPE, "application/json")], OPENAPI) }))
        .route("/onboarding", get(rest::onboarding_status))
        .route("/onboarding/user", post(rest::onboarding_user))
        .route("/onboarding/complete", post(rest::onboarding_complete))
        .route("/auth/login", post(rest::login))
        .route("/auth/logout", post(rest::logout))
        .route("/auth/me", get(rest::me))
        .route("/auth/password", post(rest::change_password))
        .route("/auth/tokens", get(rest::list_tokens).post(rest::create_token))
        .route("/auth/tokens/{id}", delete(rest::delete_token))
        .route("/users", get(rest::list_users).post(rest::create_user))
        .route("/config", get(rest::get_config))
        .route("/config/location", put(rest::set_location))
        .route("/bootstrap", get(rest::bootstrap))
        .route("/states", get(rest::list_states))
        .route("/states/{id}", get(rest::get_state))
        .route("/entities", get(rest::list_entities))
        .route("/entities/{id}", get(rest::get_entity).patch(rest::update_entity).delete(rest::delete_entity))
        .route("/devices", get(rest::list_devices))
        .route("/devices/{id}", patch(rest::update_device).delete(rest::delete_device))
        .route("/areas", get(rest::list_areas).post(rest::create_area))
        .route("/areas/{id}", put(rest::update_area).delete(rest::delete_area))
        .route("/floors", get(rest::list_floors).post(rest::create_floor))
        .route("/floors/{id}", put(rest::update_floor).delete(rest::delete_floor))
        .route("/integrations/{name}/actions/{action}", post(actions::run))
        .route("/services", get(rest::list_services))
        .route("/services/{domain}/{service}", post(rest::call_service))
        .route("/history/{id}", get(rest::history))
        .route("/sigenergy", get(crate::sigenergy::get).put(crate::sigenergy::save))
        .route("/energy", get(crate::energy::get_report))
        .route("/energy/config", get(crate::energy::get_config).put(crate::energy::put_config))
        .route("/energy/meters", get(crate::energy::candidates))
        .route("/dashboards", get(crate::dashboards::list).post(crate::dashboards::create))
        .route("/dashboards/{id}", get(crate::dashboards::get_one).put(crate::dashboards::update).delete(crate::dashboards::remove))
        .route("/dashboards/{id}/publish", post(crate::dashboards::publish))
        .route("/dashboards/{id}/discard", post(crate::dashboards::discard))
        .route("/presence", get(crate::presence::get_all))
        .route("/presence/people", post(crate::presence::create_person))
        .route("/presence/people/{id}", put(crate::presence::update_person).delete(crate::presence::delete_person))
        .route("/presence/zones", post(crate::presence::create_zone))
        .route("/presence/zones/{id}", put(crate::presence::update_zone).delete(crate::presence::delete_zone))
        .route("/presence/settings", put(crate::presence::put_settings))
        .route("/presence/sharing", put(crate::presence::set_sharing))
        .route("/presence/location", post(crate::presence::report_location))
        .route("/presence/away-routine", post(crate::presence::away_routine))
        .route("/automations", get(automations::list).post(automations::create))
        .route("/automations/validate", post(automations::validate))
        .route("/automations/{id}", get(automations::get).put(automations::update).delete(automations::delete))
        .route("/automations/{id}/run", post(automations::run))
        .route("/automations/{id}/traces", get(automations::traces))
        .route("/webhook/{id}", post(automations::webhook))
        .route("/notifications", get(automations::notifications))
        .route("/scenes", get(automations::list_scenes).post(automations::snapshot_scene))
        .route("/scenes/{id}", put(automations::update_scene).delete(automations::delete_scene))
        .route("/scenes/{id}/apply", post(automations::apply_scene))
        .route("/backup", get(automations::backup))
        .route(
            "/backup/restore",
            post(automations::restore).layer(axum::extract::DefaultBodyLimit::max(crate::backup::MAX_SIZE)),
        )
        .route("/ws", get(ws::upgrade))
        .fallback(|| async { ApiError::not_found("no such endpoint") });

    let dev_dir = app.config.web_dir.clone();
    Router::new()
        .nest("/api", api)
        .route("/metrics", get(|State(app): State<AppState>| async move {
            ([(header::CONTENT_TYPE, "text/plain; version=0.0.4")], crate::metrics::render(&app))
        }))
        .fallback(move |uri, headers| crate::web::serve(dev_dir.clone(), uri, headers))
        .layer(middleware::from_fn_with_state(app.clone(), count_and_harden))
        .with_state(app)
}

/// Keep household geometry outside the public web bundle.
async fn house_asset(
    State(app): State<AppState>,
    _: CurrentUser,
    axum::extract::Path(file): axum::extract::Path<String>,
) -> Result<Response, ApiError> {
    let mime = match file.as_str() {
        "house.json" => "application/json",
        "house.webp" => "image/webp",
        "house.glb" => "model/gltf-binary",
        _ => return Err(ApiError::not_found("unknown asset")),
    };
    let bytes = match tokio::fs::read(app.config.data_dir.join(&file)).await {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && file == "house.json" => {
            return Ok(Json(serde_json::Value::Null).into_response());
        }
        Err(_) => return Err(ApiError::not_found("asset unavailable")),
    };
    Ok((
        [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, "private, no-store"),
        ],
        bytes,
    )
        .into_response())
}
