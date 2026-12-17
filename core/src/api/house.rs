use super::{Admin, ApiError, ApiResult, AppState, CurrentUser};
use crate::db;
use axum::{extract::State, http::StatusCode, Json};
use serde::{Deserialize, Serialize};

const KEY: &str = "house.design";

#[derive(Deserialize, Serialize)]
pub(super) struct Design {
    mode: String,
    colors: [String; 6],
    features: [bool; 5],
    image: String,
    paths: [String; 6],
}

impl Design {
    fn valid(&self) -> bool {
        let image_ok = match self.mode.as_str() {
            "photo" => self
                .image
                .strip_prefix("data:image/webp;base64,")
                .is_some_and(|s| {
                    !s.is_empty()
                        && s.len() <= 1_800_000
                        && s.bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"+/=".contains(&c))
                }),
            "original" | "builder" => self.image.is_empty(),
            _ => false,
        };
        image_ok
            && self.colors.iter().all(|c| {
                c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit())
            })
            && self.paths.iter().all(|p| {
                p.len() <= 1024
                    && p.bytes()
                        .all(|c| c.is_ascii_digit() || b"MLQHV .,-".contains(&c))
            })
    }
}

pub(super) async fn read(
    State(app): State<AppState>,
    _: CurrentUser,
) -> ApiResult<Json<Option<Design>>> {
    Ok(Json(
        db::kv_get_json::<Option<Design>>(&app.db, KEY)
            .await?
            .flatten(),
    ))
}

pub(super) async fn save(
    State(app): State<AppState>,
    _: Admin,
    Json(design): Json<Option<Design>>,
) -> ApiResult<StatusCode> {
    if design.as_ref().is_some_and(|d| !d.valid()) {
        return Err(ApiError::bad_request("Invalid house design"));
    }
    db::kv_set_json(&app.db, KEY, &design).await?;
    Ok(StatusCode::NO_CONTENT)
}
