//! Custom dashboards: card layouts arranged in a visual editor.
//!
//! Each dashboard has a draft that the editor saves as you work and a published copy
//! that everyone sees. Publishing copies the draft; discarding goes back to the
//! published copy. Every dashboard has two layouts: one for phones (two columns) and
//! one for wall panels (a configurable number of columns).

use anyhow::{bail, Result};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::Row;

use crate::api::{Admin, ApiError, ApiResult, AppState, CurrentUser};
use crate::db;
use crate::util::{now_ms, random_token, slugify};

const PREFIX: &str = "dashboard:";
const MAX_CARDS: usize = 200;
pub const CARD_TYPES: &[&str] = &["entity", "history", "camera", "scene", "heading", "energy", "people"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Card {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// History cards: how many hours to show.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hours: Option<u32>,
    /// Width and height in grid cells.
    #[serde(default = "one")]
    pub w: u8,
    #[serde(default = "one")]
    pub h: u8,
}

fn one() -> u8 {
    1
}

fn four() -> u8 {
    4
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layouts {
    #[serde(default)]
    pub phone: Vec<Card>,
    #[serde(default)]
    pub panel: Vec<Card>,
    #[serde(default = "four")]
    pub panel_columns: u8,
}

impl Default for Layouts {
    fn default() -> Self {
        Self { phone: Vec::new(), panel: Vec::new(), panel_columns: 4 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Dashboard {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
    pub draft: Layouts,
    #[serde(default)]
    pub published: Option<Layouts>,
    pub updated_at: i64,
    #[serde(default)]
    pub published_at: Option<i64>,
}

fn check_layouts(l: &Layouts) -> Result<()> {
    if !(2..=8).contains(&l.panel_columns) {
        bail!("wall panels have 2 to 8 columns");
    }
    for (layout, cards, cols) in [("phone", &l.phone, 2u8), ("panel", &l.panel, l.panel_columns)] {
        if cards.len() > MAX_CARDS {
            bail!("a layout holds at most {MAX_CARDS} cards");
        }
        let mut ids = std::collections::HashSet::new();
        for c in cards {
            if c.id.is_empty() || c.id.len() > 40 || !ids.insert(&c.id) {
                bail!("card ids must be unique");
            }
            if !CARD_TYPES.contains(&c.kind.as_str()) {
                bail!("unknown card type {}", c.kind);
            }
            if c.w == 0 || c.w > cols || c.h == 0 || c.h > 4 {
                bail!("{layout} card {} is too big for the grid", c.id);
            }
            let needs_entity = matches!(c.kind.as_str(), "entity" | "history" | "camera");
            if needs_entity && c.entity_id.as_deref().unwrap_or("").is_empty() {
                bail!("{} cards need a device", c.kind);
            }
            if c.kind == "scene" && c.scene_id.as_deref().unwrap_or("").is_empty() {
                bail!("scene cards need a scene");
            }
            if c.title.as_ref().is_some_and(|t| t.len() > 80) {
                bail!("titles are at most 80 characters");
            }
            if c.hours.is_some_and(|h| h == 0 || h > 24 * 31) {
                bail!("history covers 1 hour to 31 days");
            }
        }
    }
    Ok(())
}

async fn load(db: &db::Db, id: &str) -> Result<Option<Dashboard>> {
    db::kv_get_json(db, &format!("{PREFIX}{id}")).await
}

async fn save(db: &db::Db, d: &Dashboard) -> Result<()> {
    db::kv_set_json(db, &format!("{PREFIX}{}", d.id), d).await
}

pub async fn all(db: &db::Db) -> Result<Vec<Dashboard>> {
    let rows = sqlx::query("SELECT value FROM kv WHERE key >= ? AND key < ? ORDER BY key").bind(PREFIX).bind("dashboard;").fetch_all(db).await?;
    let mut out: Vec<Dashboard> = rows.iter().filter_map(|r| serde_json::from_str(r.get::<&str, _>(0)).ok()).collect();
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(out)
}

fn summary(d: &Dashboard) -> Value {
    json!({
        "id": d.id, "name": d.name, "icon": d.icon,
        "published": d.published.is_some(),
        "unpublished_changes": d.published.as_ref() != Some(&d.draft),
        "updated_at": d.updated_at, "published_at": d.published_at,
    })
}

// ---- API ----

pub async fn list(State(app): State<AppState>, CurrentUser(u): CurrentUser) -> ApiResult<Json<Vec<Value>>> {
    // Only admins see dashboards that were never published.
    Ok(Json(all(&app.db).await?.iter().filter(|d| u.is_admin || d.published.is_some()).map(summary).collect()))
}

pub async fn get_one(State(app): State<AppState>, CurrentUser(u): CurrentUser, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let d = load(&app.db, &id).await?.filter(|d| u.is_admin || d.published.is_some()).ok_or_else(|| ApiError::not_found("no such dashboard"))?;
    let mut v = serde_json::to_value(&d).map_err(anyhow::Error::from)?;
    if !u.is_admin {
        v.as_object_mut().unwrap().remove("draft");
    }
    v["unpublished_changes"] = json!(d.published.as_ref() != Some(&d.draft));
    Ok(Json(v))
}

#[derive(Deserialize)]
pub struct CreateInput {
    name: String,
    #[serde(default)]
    icon: Option<String>,
    /// Copy another dashboard's draft.
    #[serde(default)]
    copy_from: Option<String>,
}

fn check_name(name: &str) -> ApiResult<()> {
    if name.trim().is_empty() || name.len() > 64 {
        return Err(ApiError::bad_request("name must be 1–64 characters"));
    }
    Ok(())
}

pub async fn create(State(app): State<AppState>, _a: Admin, Json(i): Json<CreateInput>) -> ApiResult<(StatusCode, Json<Dashboard>)> {
    check_name(&i.name)?;
    let draft = match &i.copy_from {
        Some(src) => load(&app.db, src).await?.ok_or_else(|| ApiError::not_found("no such dashboard"))?.draft,
        None => Layouts::default(),
    };
    let id = format!("{}_{}", slugify(&i.name), &random_token()[..6]);
    let d = Dashboard { id, name: i.name.trim().into(), icon: i.icon, draft, published: None, updated_at: now_ms(), published_at: None };
    save(&app.db, &d).await?;
    Ok((StatusCode::CREATED, Json(d)))
}

#[derive(Deserialize)]
pub struct UpdateInput {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    draft: Option<Layouts>,
}

pub async fn update(State(app): State<AppState>, _a: Admin, Path(id): Path<String>, Json(i): Json<UpdateInput>) -> ApiResult<Json<Value>> {
    let mut d = load(&app.db, &id).await?.ok_or_else(|| ApiError::not_found("no such dashboard"))?;
    if let Some(n) = i.name {
        check_name(&n)?;
        d.name = n.trim().into();
    }
    if i.icon.is_some() {
        d.icon = i.icon;
    }
    if let Some(l) = i.draft {
        check_layouts(&l).map_err(|e| ApiError::bad_request(e.to_string()))?;
        d.draft = l;
    }
    d.updated_at = now_ms();
    save(&app.db, &d).await?;
    Ok(Json(summary(&d)))
}

pub async fn publish(State(app): State<AppState>, _a: Admin, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let mut d = load(&app.db, &id).await?.ok_or_else(|| ApiError::not_found("no such dashboard"))?;
    check_layouts(&d.draft).map_err(|e| ApiError::bad_request(e.to_string()))?;
    d.published = Some(d.draft.clone());
    d.published_at = Some(now_ms());
    save(&app.db, &d).await?;
    Ok(Json(summary(&d)))
}

pub async fn discard(State(app): State<AppState>, _a: Admin, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let mut d = load(&app.db, &id).await?.ok_or_else(|| ApiError::not_found("no such dashboard"))?;
    let Some(p) = d.published.clone() else { return Err(ApiError::bad_request("nothing published yet")) };
    d.draft = p;
    d.updated_at = now_ms();
    save(&app.db, &d).await?;
    Ok(Json(summary(&d)))
}

pub async fn remove(State(app): State<AppState>, _a: Admin, Path(id): Path<String>) -> ApiResult<StatusCode> {
    let n = sqlx::query("DELETE FROM kv WHERE key = ?").bind(format!("{PREFIX}{id}")).execute(&app.db).await.map_err(anyhow::Error::from)?.rows_affected();
    if n == 0 {
        return Err(ApiError::not_found("no such dashboard"));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(id: &str, kind: &str, w: u8) -> Card {
        Card { id: id.into(), kind: kind.into(), entity_id: Some("light.a".into()), scene_id: None, title: None, hours: None, w, h: 1 }
    }

    #[test]
    fn layout_rules() {
        let mut l = Layouts { phone: vec![card("a", "entity", 2)], panel: vec![card("a", "history", 4)], panel_columns: 4 };
        assert!(check_layouts(&l).is_ok());
        l.phone[0].w = 3;
        assert!(check_layouts(&l).is_err(), "phone has two columns");
        l.phone[0].w = 1;
        l.phone.push(card("a", "entity", 1));
        assert!(check_layouts(&l).is_err(), "duplicate ids");
        l.phone.pop();
        l.panel.push(Card { scene_id: None, ..card("s", "scene", 1) });
        assert!(check_layouts(&l).is_err(), "scene needs a scene");
        l.panel.pop();
        l.panel.push(card("x", "weather", 1));
        assert!(check_layouts(&l).is_err());
    }

    #[tokio::test]
    async fn draft_publish_discard() {
        let db = crate::db::open_memory().await.unwrap();
        let mut d = Dashboard { id: "wall".into(), name: "Wall".into(), icon: None, draft: Layouts::default(), published: None, updated_at: 0, published_at: None };
        save(&db, &d).await.unwrap();
        // A neighbouring key must not show up.
        db::kv_set(&db, "dashboards.order", "[]").await.unwrap();
        assert_eq!(all(&db).await.unwrap().len(), 1);
        d.draft.phone.push(card("a", "entity", 1));
        assert_eq!(summary(&d)["unpublished_changes"], json!(true));
        d.published = Some(d.draft.clone());
        assert_eq!(summary(&d)["unpublished_changes"], json!(false));
    }
}
