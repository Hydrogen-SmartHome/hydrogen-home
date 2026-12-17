//! Hydrogen integration SDK.
//!
//! An integration is a separate process that talks to the Hydrogen core over MQTT
//! (protocol: docs/protocol.md). This crate handles the connection, last-will,
//! re-announcing after reconnects, and command acknowledgements.
//!
//! ```no_run
//! use hydrogen_sdk::*;
//! use serde_json::json;
//!
//! # async fn demo() -> anyhow::Result<()> {
//! let (h2, mut commands) = Integration::connect(Options::from_env("my-integration")).await?;
//! h2.announce(
//!     Some(Device::new("lamp-1", "Desk Lamp")),
//!     vec![EntityInfo::new("lamp-1", Kind::Light, "Desk Lamp").capabilities(json!({"brightness": true}))],
//! ).await?;
//! h2.set_state("lamp-1", json!("off"), None).await?;
//! while let Some(cmd) = commands.next().await {
//!     match cmd.service.as_str() {
//!         "turn_on" => { h2.set_state(&cmd.unique_id, json!("on"), None).await?; cmd.ok().await }
//!         _ => cmd.fail("unsupported").await,
//!     }
//! }
//! # Ok(()) }
//! ```

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{bail, Result};
use rumqttc::{AsyncClient, Event, LastWill, MqttOptions, Packet, QoS};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use tokio::sync::mpsc;

pub use serde_json;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Light,
    Switch,
    Sensor,
    BinarySensor,
    Climate,
    Cover,
    Lock,
    MediaPlayer,
    Camera,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Device {
    pub unique_id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manufacturer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sw_version: Option<String>,
    /// Room name to put the device in when it is first seen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggested_area: Option<String>,
}

impl Device {
    pub fn new(unique_id: impl Into<String>, name: impl Into<String>) -> Self {
        Self { unique_id: unique_id.into(), name: name.into(), ..Default::default() }
    }
    pub fn manufacturer(mut self, m: impl Into<String>) -> Self {
        self.manufacturer = Some(m.into());
        self
    }
    pub fn model(mut self, m: impl Into<String>) -> Self {
        self.model = Some(m.into());
        self
    }
    pub fn sw_version(mut self, v: impl Into<String>) -> Self {
        self.sw_version = Some(v.into());
        self
    }
    pub fn area(mut self, a: impl Into<String>) -> Self {
        self.suggested_area = Some(a.into());
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EntityInfo {
    pub unique_id: String,
    pub kind: Kind,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_class: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(skip_serializing_if = "Value::is_null")]
    pub capabilities: Value,
}

impl EntityInfo {
    pub fn new(unique_id: impl Into<String>, kind: Kind, name: impl Into<String>) -> Self {
        Self {
            unique_id: unique_id.into(),
            kind,
            name: name.into(),
            object_id: None,
            icon: None,
            device_class: None,
            unit: None,
            capabilities: Value::Null,
        }
    }
    pub fn object_id(mut self, o: impl Into<String>) -> Self {
        self.object_id = Some(o.into());
        self
    }
    pub fn device_class(mut self, d: impl Into<String>) -> Self {
        self.device_class = Some(d.into());
        self
    }
    pub fn unit(mut self, u: impl Into<String>) -> Self {
        self.unit = Some(u.into());
        self
    }
    pub fn icon(mut self, i: impl Into<String>) -> Self {
        self.icon = Some(i.into());
        self
    }
    pub fn capabilities(mut self, c: Value) -> Self {
        self.capabilities = c;
        self
    }
}

/// Connection options. `from_env` reads H2_MQTT_HOST/PORT/USER/PASSWORD, which the
/// core sets for integrations it supervises.
#[derive(Debug, Clone)]
pub struct Options {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
}

impl Options {
    pub fn new(name: impl Into<String>, host: impl Into<String>, port: u16) -> Self {
        Self { name: name.into(), host: host.into(), port, username: None, password: None }
    }

    pub fn from_env(name: impl Into<String>) -> Self {
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        Self {
            name: name.into(),
            host: env("H2_MQTT_HOST").unwrap_or_else(|| "127.0.0.1".into()),
            port: env("H2_MQTT_PORT").and_then(|p| p.parse().ok()).unwrap_or(1883),
            // The embedded broker's default user, when only a password is given.
            username: env("H2_MQTT_USER").or_else(|| env("H2_MQTT_PASSWORD").map(|_| "hydrogen".into())),
            password: env("H2_MQTT_PASSWORD"),
        }
    }

    pub fn credentials(mut self, user: impl Into<String>, password: impl Into<String>) -> Self {
        self.username = Some(user.into());
        self.password = Some(password.into());
        self
    }
}

/// A command from the core. Reply exactly once with `ok()` or `fail()`; dropping it
/// without replying makes the caller time out.
///
/// Integration actions (requests that aren't about one entity, such as "start
/// pairing") arrive as commands with an empty `entity_id`; `service` is the action
/// name. See [`Command::is_action`] and [`Command::ok_with`].
#[derive(Debug, Deserialize)]
pub struct Command {
    pub id: u64,
    #[serde(default)]
    pub entity_id: String,
    #[serde(default)]
    pub unique_id: String,
    #[serde(alias = "action")]
    pub service: String,
    #[serde(default)]
    pub data: Value,
    #[serde(skip)]
    reply: Option<Integration>,
}

impl Command {
    pub fn data_f64(&self, key: &str) -> Option<f64> {
        self.data.get(key).and_then(Value::as_f64)
    }

    /// True for an integration action rather than an entity command.
    pub fn is_action(&self) -> bool {
        self.entity_id.is_empty()
    }

    pub async fn ok(self) {
        self.respond(json!({"id": self.id, "ok": true})).await
    }

    /// Acknowledge with result data (for actions, e.g. a pairing code).
    pub async fn ok_with(self, data: Value) {
        self.respond(json!({"id": self.id, "ok": true, "data": data})).await
    }

    pub async fn fail(self, error: impl Into<String>) {
        self.respond(json!({"id": self.id, "ok": false, "error": error.into()})).await
    }

    async fn respond(&self, payload: Value) {
        if let Some(h2) = &self.reply {
            let topic = format!("h2/{}/result", h2.name);
            if let Err(e) = h2.client.publish(topic, QoS::AtLeastOnce, false, payload.to_string()).await {
                tracing::warn!(error = %e, "failed to send command result");
            }
        }
    }
}

pub struct Commands(mpsc::Receiver<Command>);

impl Commands {
    pub async fn next(&mut self) -> Option<Command> {
        self.0.recv().await
    }
}

#[derive(Default)]
struct Cache {
    /// device uid -> discovery payload
    discovery: BTreeMap<String, Value>,
    /// entity uid -> last state payload
    states: BTreeMap<String, Value>,
}

/// Handle for talking to the core. Cheap to clone.
#[derive(Clone)]
pub struct Integration {
    name: Arc<str>,
    client: AsyncClient,
    cache: Arc<Mutex<Cache>>,
}

impl std::fmt::Debug for Integration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Integration").field("name", &self.name).finish()
    }
}

fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

fn valid_uid(s: &str) -> bool {
    !s.is_empty() && !s.contains(['/', '+', '#'])
}

impl Integration {
    /// Connect to the broker. Returns once the connection loop is running; announcements
    /// made before the first connect are sent as soon as it completes.
    pub async fn connect(opts: Options) -> Result<(Integration, Commands)> {
        if !valid_name(&opts.name) {
            bail!("integration name must match [a-z0-9_-]{{1,64}}");
        }
        let status = format!("h2/{}/status", opts.name);
        let mut mo = MqttOptions::new(format!("h2-{}-{}", opts.name, std::process::id()), opts.host.clone(), opts.port);
        mo.set_keep_alive(Duration::from_secs(15));
        mo.set_max_packet_size(512 * 1024, 512 * 1024);
        mo.set_last_will(LastWill::new(&status, "offline", QoS::AtLeastOnce, true));
        if let (Some(u), Some(p)) = (&opts.username, &opts.password) {
            mo.set_credentials(u.clone(), p.clone());
        }
        let (client, mut eventloop) = AsyncClient::new(mo, 256);
        let h2 = Integration { name: opts.name.clone().into(), client: client.clone(), cache: Arc::default() };
        let (tx, rx) = mpsc::channel(64);

        let me = h2.clone();
        tokio::spawn(async move {
            let mut backoff = Duration::from_millis(250);
            loop {
                match eventloop.poll().await {
                    Ok(Event::Incoming(Packet::ConnAck(_))) => {
                        backoff = Duration::from_millis(250);
                        tracing::info!(integration = %me.name, "connected to Hydrogen");
                        if let Err(e) = me.on_connect(&status).await {
                            tracing::warn!(error = %e, "failed to announce after connect");
                        }
                    }
                    Ok(Event::Incoming(Packet::Publish(p))) => {
                        match serde_json::from_slice::<Command>(&p.payload) {
                            Ok(mut cmd) => {
                                cmd.reply = Some(me.clone());
                                if tx.send(cmd).await.is_err() {
                                    break;
                                }
                            }
                            Err(e) => tracing::warn!(topic = p.topic, error = %e, "malformed command"),
                        }
                    }
                    Ok(_) => {}
                    Err(e) => {
                        tracing::warn!(error = %e, "connection to Hydrogen lost; retrying in {:?}", backoff);
                        tokio::time::sleep(backoff).await;
                        backoff = (backoff * 2).min(Duration::from_secs(30));
                    }
                }
            }
        });
        Ok((h2, Commands(rx)))
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    async fn on_connect(&self, status: &str) -> Result<()> {
        self.client.subscribe(format!("h2/{}/command/+", self.name), QoS::AtLeastOnce).await?;
        self.client.subscribe(format!("h2/{}/action", self.name), QoS::AtLeastOnce).await?;
        // Re-send everything: the broker may have restarted with the core and lost retained messages.
        let (disc, states) = {
            let c = self.cache.lock().unwrap();
            (c.discovery.clone(), c.states.clone())
        };
        for (uid, v) in disc {
            self.publish(&format!("discovery/{uid}"), &v, true).await?;
        }
        for (uid, v) in states {
            self.publish(&format!("state/{uid}"), &v, true).await?;
        }
        self.client.publish(status, QoS::AtLeastOnce, true, "online").await?;
        Ok(())
    }

    async fn publish(&self, suffix: &str, v: &Value, retain: bool) -> Result<()> {
        let topic = format!("h2/{}/{suffix}", self.name);
        self.client.publish(topic, QoS::AtLeastOnce, retain, serde_json::to_vec(v)?).await?;
        Ok(())
    }

    /// Announce a device and its entities (or standalone entities with `device: None`).
    pub async fn announce(&self, device: Option<Device>, entities: Vec<EntityInfo>) -> Result<()> {
        for e in &entities {
            if !valid_uid(&e.unique_id) {
                bail!("invalid entity unique_id {:?}", e.unique_id);
            }
        }
        let key = match &device {
            Some(d) => d.unique_id.clone(),
            None => entities.first().map(|e| format!("_{}", e.unique_id)).unwrap_or_default(),
        };
        if !valid_uid(&key) {
            bail!("invalid device unique_id {key:?}");
        }
        let payload = json!({"device": device, "entities": entities});
        self.cache.lock().unwrap().discovery.insert(key.clone(), payload.clone());
        self.publish(&format!("discovery/{key}"), &payload, true).await
    }

    /// Remove a previously announced device and its entities.
    pub async fn remove_device(&self, device_uid: &str) -> Result<()> {
        self.cache.lock().unwrap().discovery.remove(device_uid);
        let topic = format!("h2/{}/discovery/{device_uid}", self.name);
        self.client.publish(topic, QoS::AtLeastOnce, true, Vec::<u8>::new()).await?;
        Ok(())
    }

    /// Report an entity's state. Attributes are merged into the existing ones;
    /// set an attribute to `null` to remove it.
    pub async fn set_state(&self, unique_id: &str, value: Value, attributes: Option<Map<String, Value>>) -> Result<()> {
        let mut payload = json!({"state": value});
        if let Some(a) = attributes {
            payload["attributes"] = Value::Object(a);
        }
        {
            // Cache the merged view so a reconnect restores the full picture.
            let mut c = self.cache.lock().unwrap();
            let entry = c.states.entry(unique_id.to_string()).or_insert_with(|| json!({"state": null, "attributes": {}}));
            entry["state"] = payload["state"].clone();
            if let (Some(Value::Object(new)), Some(old)) = (payload.get("attributes"), entry.get_mut("attributes").and_then(Value::as_object_mut)) {
                for (k, v) in new {
                    if v.is_null() {
                        old.remove(k);
                    } else {
                        old.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        self.publish(&format!("state/{unique_id}"), &payload, true).await
    }

    /// Fire a momentary event (button press, doorbell...).
    pub async fn event(&self, unique_id: &str, event: &str, data: Value) -> Result<()> {
        self.publish(&format!("event/{unique_id}"), &json!({"event": event, "data": data}), false).await
    }

    /// Announce going offline and disconnect.
    pub async fn shutdown(&self) -> Result<()> {
        self.client.publish(format!("h2/{}/status", self.name), QoS::AtLeastOnce, true, "offline").await?;
        tokio::time::sleep(Duration::from_millis(100)).await;
        self.client.disconnect().await?;
        Ok(())
    }
}

/// Helper: build an attributes map from a JSON object literal.
pub fn attrs(v: Value) -> Option<Map<String, Value>> {
    v.as_object().cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_serialisation_matches_protocol() {
        let e = EntityInfo::new("t1", Kind::BinarySensor, "Door").device_class("door");
        assert_eq!(serde_json::to_value(&e).unwrap(), json!({"unique_id": "t1", "kind": "binary_sensor", "name": "Door", "device_class": "door"}));
        let d = Device::new("d1", "Hub").area("Hallway");
        assert_eq!(serde_json::to_value(&d).unwrap(), json!({"unique_id": "d1", "name": "Hub", "suggested_area": "Hallway"}));
    }

    #[test]
    fn actions_parse_as_commands() {
        let c: Command = serde_json::from_value(json!({"id": 3, "action": "permit_join", "data": {"seconds": 60}})).unwrap();
        assert!(c.is_action());
        assert_eq!(c.service, "permit_join");
        let c: Command = serde_json::from_value(json!({"id": 4, "entity_id": "light.a", "unique_id": "a", "service": "turn_on"})).unwrap();
        assert!(!c.is_action());
    }

    #[test]
    fn names_and_uids() {
        assert!(valid_name("hue"));
        assert!(!valid_name("Hue Bridge"));
        assert!(valid_uid("0x00158d0001a2b3c4_light"));
        assert!(!valid_uid("a/b"));
    }
}
