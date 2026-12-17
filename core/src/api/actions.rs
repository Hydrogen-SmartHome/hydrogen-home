//! Integration actions: requests to an integration that aren't about one entity,
//! such as opening a Zigbee network for pairing or commissioning a Matter device.

use std::time::Duration;

use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use super::{Admin, ApiError, ApiResult, AppState};

#[derive(Deserialize, Default)]
pub struct ActionBody {
    #[serde(default)]
    data: Value,
    /// Seconds to wait for the answer (commissioning can take a while). 1–300, default 30.
    #[serde(default)]
    timeout_s: Option<u64>,
}

fn valid(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

pub async fn run(State(app): State<AppState>, _a: Admin, Path((name, action)): Path<(String, String)>, body: Option<Json<ActionBody>>) -> ApiResult<Json<Value>> {
    if !valid(&name) || !valid(&action) {
        return Err(ApiError::bad_request("invalid integration or action name"));
    }
    let b = body.map(|Json(b)| b).unwrap_or_default();
    let timeout = Duration::from_secs(b.timeout_s.unwrap_or(30).clamp(1, 300));
    let data = if b.data.is_null() { json!({}) } else { b.data };
    let result = app.hub.action(&name, &action, data, timeout).await?;
    Ok(Json(json!({"result": result})))
}
