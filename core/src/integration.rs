//! Helpers shared by every integration transport (in-process and MQTT).

use anyhow::{anyhow, Result};
use serde::Deserialize;
use serde_json::Value;

use crate::model::{normalize_state, Attributes, Entity};
use crate::registry::{DeviceSpec, EntitySpec};
use crate::state::{AttrMode, Event};
use crate::App;

/// A discovery announcement: an optional device plus its entities.
#[derive(Debug, Clone, Deserialize)]
pub struct Announcement {
    #[serde(default)]
    pub device: Option<DeviceSpec>,
    #[serde(default)]
    pub entities: Vec<EntitySpec>,
}

pub async fn announce(app: &App, integration: &str, a: Announcement) -> Result<Vec<Entity>> {
    let device_uid = match a.device {
        Some(d) => {
            let uid = d.unique_id.clone();
            app.registry.upsert_device(integration, d).await?;
            Some(uid)
        }
        None => None,
    };
    let mut out = Vec::with_capacity(a.entities.len());
    for mut spec in a.entities {
        if spec.device_unique_id.is_none() {
            spec.device_unique_id = device_uid.clone();
        }
        out.push(app.registry.upsert_entity(integration, spec).await?);
    }
    Ok(out)
}

/// A state report from an integration.
#[derive(Debug, Clone, Deserialize)]
pub struct StateReport {
    #[serde(alias = "state")]
    pub value: Value,
    #[serde(default)]
    pub attributes: Option<Attributes>,
    /// Replace all attributes instead of merging.
    #[serde(default)]
    pub replace: bool,
}

pub fn report_state(app: &App, integration: &str, unique_id: &str, r: StateReport) -> Result<()> {
    let e = app
        .registry
        .entity_by_unique(integration, unique_id)
        .ok_or_else(|| anyhow!("{integration}: state for unknown entity {unique_id}"))?;
    let value = normalize_state(e.kind, r.value).map_err(|m| anyhow!("{}: {m}", e.id))?;
    let mode = if r.replace { AttrMode::Replace } else { AttrMode::Merge };
    app.states.set(&e.id, value, r.attributes, mode);
    Ok(())
}

pub fn report_event(app: &App, integration: &str, unique_id: &str, event: String, data: Value) -> Result<()> {
    let e = app
        .registry
        .entity_by_unique(integration, unique_id)
        .ok_or_else(|| anyhow!("{integration}: event for unknown entity {unique_id}"))?;
    if integration == "vesync" && event == "cooking_finished" {
        let basket = data.get("basket").and_then(Value::as_str).unwrap_or("Basket");
        let name = e.capabilities.get("appliance").and_then(Value::as_str).unwrap_or("COSORI");
        app.automations.notify(app, format!("{basket} has finished cooking."), Some(name.into()), "VeSync");
    }
    app.bus.send(Event::Device { entity_id: e.id, event, data });
    Ok(())
}

/// Mark every entity of an integration unavailable (it went offline).
pub fn mark_unavailable(app: &App, integration: &str) {
    for e in app.registry.entities().into_iter().filter(|e| e.integration == integration) {
        app.states.set(&e.id, Value::String(crate::model::UNAVAILABLE.into()), None, AttrMode::Merge);
    }
}
