use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use super::{Admin, ApiError, ApiResult, AppState, CurrentUser};
use crate::automation::{engine::Summary, Automation};
use crate::scenes::{self, Scene};

pub async fn list(State(app): State<AppState>, _u: CurrentUser) -> Json<Vec<Summary>> {
    Json(app.automations.list())
}

pub async fn get(State(app): State<AppState>, _u: CurrentUser, Path(id): Path<String>) -> ApiResult<Json<Summary>> {
    app.automations.get(&id).map(Json).ok_or_else(|| ApiError::not_found("no such automation"))
}

pub async fn create(State(app): State<AppState>, _a: Admin, Json(cfg): Json<Value>) -> ApiResult<(StatusCode, Json<Summary>)> {
    let id = app.automations.save(&app, None, cfg).await?;
    Ok((StatusCode::CREATED, Json(app.automations.get(&id).unwrap())))
}

pub async fn update(State(app): State<AppState>, _a: Admin, Path(id): Path<String>, Json(cfg): Json<Value>) -> ApiResult<Json<Summary>> {
    if app.automations.get(&id).is_none() {
        return Err(ApiError::not_found("no such automation"));
    }
    app.automations.save(&app, Some(&id), cfg).await?;
    Ok(Json(app.automations.get(&id).unwrap()))
}

pub async fn delete(State(app): State<AppState>, _a: Admin, Path(id): Path<String>) -> ApiResult<StatusCode> {
    if app.automations.delete(&app, &id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("no such automation"))
    }
}

#[derive(Deserialize, Default)]
pub struct RunBody {
    #[serde(default)]
    pub skip_conditions: bool,
}

pub async fn run(State(app): State<AppState>, _u: CurrentUser, Path(id): Path<String>, body: Option<Json<RunBody>>) -> ApiResult<StatusCode> {
    let skip = body.map(|b| b.skip_conditions).unwrap_or(false);
    if app.automations.fire(&app, &id, json!({"type": "manual"}), skip) {
        Ok(StatusCode::ACCEPTED)
    } else {
        Err(ApiError::not_found("no such automation"))
    }
}

pub async fn traces(State(app): State<AppState>, _u: CurrentUser, Path(id): Path<String>) -> Json<Value> {
    Json(json!(app.automations.traces(&id)))
}

/// Check a config without saving it; used by the code editor.
pub async fn validate(_u: CurrentUser, Json(cfg): Json<Value>) -> Json<Value> {
    match Automation::parse(&cfg) {
        Ok(_) => Json(json!({"ok": true})),
        Err(e) => Json(json!({"ok": false, "error": e})),
    }
}

/// Unauthenticated by design: the webhook id is the secret.
pub async fn webhook(State(app): State<AppState>, Path(id): Path<String>, body: Option<Json<Value>>) -> StatusCode {
    let n = app.automations.webhook(&app, &id, body.map(|b| b.0).unwrap_or(Value::Null));
    if n > 0 { StatusCode::ACCEPTED } else { StatusCode::NOT_FOUND }
}

pub async fn notifications(State(app): State<AppState>, _u: CurrentUser) -> Json<Value> {
    Json(json!(app.automations.notifications()))
}

// ---- scenes ----

pub async fn list_scenes(State(app): State<AppState>, _u: CurrentUser) -> Json<Vec<Scene>> {
    Json(app.scenes.list())
}

#[derive(Deserialize)]
pub struct SnapshotBody {
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
    pub entity_ids: Vec<String>,
}

/// Create a scene from the current state of some entities.
pub async fn snapshot_scene(State(app): State<AppState>, _a: Admin, Json(b): Json<SnapshotBody>) -> ApiResult<(StatusCode, Json<Scene>)> {
    Ok((StatusCode::CREATED, Json(app.scenes.snapshot(&app, &b.name, b.icon, &b.entity_ids).await?)))
}

pub async fn update_scene(State(app): State<AppState>, _a: Admin, Path(id): Path<String>, Json(mut s): Json<Scene>) -> ApiResult<Json<Scene>> {
    if app.scenes.get(&id).is_none() {
        return Err(ApiError::not_found("no such scene"));
    }
    s.id = id;
    Ok(Json(app.scenes.save(&app, s).await?))
}

pub async fn delete_scene(State(app): State<AppState>, _a: Admin, Path(id): Path<String>) -> ApiResult<StatusCode> {
    if app.scenes.delete(&app, &id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("no such scene"))
    }
}

#[derive(Deserialize, Default)]
pub struct ApplyBody {
    /// Seconds for lights to fade.
    #[serde(default)]
    pub transition: Option<f64>,
}

pub async fn apply_scene(State(app): State<AppState>, _u: CurrentUser, Path(id): Path<String>, body: Option<Json<ApplyBody>>) -> ApiResult<Json<Value>> {
    if app.scenes.get(&id).is_none() {
        return Err(ApiError::not_found("no such scene"));
    }
    let results = scenes::apply(&app, &id, body.and_then(|b| b.transition)).await?;
    Ok(Json(json!({"results": results})))
}

// ---- backups ----

pub async fn backup(State(app): State<AppState>, _a: Admin) -> ApiResult<axum::response::Response> {
    use axum::response::IntoResponse;
    let data = crate::backup::create(&app).await?;
    let name = format!("hydrogen-{}.h2backup", chrono::Local::now().format("%Y-%m-%d"));
    Ok((
        [
            (axum::http::header::CONTENT_TYPE, "application/gzip".to_string()),
            (axum::http::header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\"")),
        ],
        data,
    )
        .into_response())
}

/// Stage an uploaded backup and restart to apply it.
pub async fn restore(State(app): State<AppState>, _a: Admin, body: axum::body::Bytes) -> ApiResult<Json<Value>> {
    let dir = app.config.data_dir.clone();
    let data = body.to_vec();
    tokio::task::spawn_blocking(move || crate::backup::stage(&dir, &data)).await.map_err(|e| ApiError::bad_request(e.to_string()))??;
    app.restart.store(true, std::sync::atomic::Ordering::SeqCst);
    let a = app.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        a.shutdown.trigger();
    });
    Ok(Json(json!({"restarting": true})))
}
