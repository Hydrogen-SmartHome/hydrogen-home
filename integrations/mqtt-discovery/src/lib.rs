//! MQTT discovery bridge.
//!
//! Listens for discovery configs under `homeassistant/` (the convention used by
//! Zigbee2MQTT, Tasmota, ESPHome and many DIY devices), subscribes to each entity's
//! topics, and exposes the entities to Hydrogen through the integration SDK.

pub mod color;
pub mod ha;
pub mod template;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;

use anyhow::Result;
use hydrogen_sdk::{Command, Integration, Options};
use rumqttc::{AsyncClient, Event, MqttOptions, Packet, QoS};
use tokio::sync::mpsc;

use ha::{EntityState, Mapped, Role};

pub const NAME: &str = "mqtt-discovery";

#[derive(Debug, Clone)]
pub struct Settings {
    /// Where the devices publish (defaults to the same broker as Hydrogen).
    pub device_broker: Options,
    pub prefix: String,
}

impl Settings {
    pub fn from_env() -> Self {
        let mut device_broker = Options::from_env(NAME);
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        if let Some(h) = env("H2_DISCOVERY_HOST") {
            device_broker.host = h;
            device_broker.port = env("H2_DISCOVERY_PORT").and_then(|p| p.parse().ok()).unwrap_or(1883);
            device_broker.username = env("H2_DISCOVERY_USER");
            device_broker.password = env("H2_DISCOVERY_PASSWORD");
        }
        Self { device_broker, prefix: env("H2_DISCOVERY_PREFIX").unwrap_or_else(|| "homeassistant".into()) }
    }
}

enum Input {
    Mqtt(String, Vec<u8>),
    Connected,
}

struct Bridge {
    h2: Integration,
    devices: AsyncClient,
    prefix: String,
    entities: HashMap<String, Mapped>,
    states: HashMap<String, EntityState>,
    /// topic -> [(entity uid, role)]
    routes: HashMap<String, Vec<(String, Role)>>,
    /// discovery config topic -> entity uid
    config_topics: HashMap<String, String>,
    /// device key -> entity uids
    by_device: BTreeMap<String, Vec<String>>,
    subscribed: HashSet<String>,
}

impl Bridge {
    async fn subscribe(&mut self, topic: &str) {
        if self.subscribed.insert(topic.to_string()) {
            if let Err(e) = self.devices.subscribe(topic, QoS::AtMostOnce).await {
                tracing::warn!(topic, error = %e, "subscribe failed");
            }
        }
    }

    fn rebuild_routes(&mut self) {
        self.routes.clear();
        for (uid, m) in &self.entities {
            for (t, r) in m.subscriptions() {
                self.routes.entry(t).or_default().push((uid.clone(), r));
            }
        }
    }

    async fn announce_device(&self, key: &str) -> Result<()> {
        let uids = self.by_device.get(key).cloned().unwrap_or_default();
        let ms: Vec<&Mapped> = uids.iter().filter_map(|u| self.entities.get(u)).collect();
        if ms.is_empty() {
            return self.h2.remove_device(key).await;
        }
        self.h2.announce(ms[0].device.clone(), ms.iter().map(|m| m.info.clone()).collect()).await
    }

    async fn on_config(&mut self, topic: &str, payload: &[u8]) -> Result<()> {
        // <prefix>/<component>/[<node_id>/]<object_id>/config
        let rest = &topic[self.prefix.len() + 1..];
        let parts: Vec<&str> = rest.split('/').collect();
        let (component, node, object) = match parts[..] {
            [c, o, "config"] => (c, None, o),
            [c, n, o, "config"] => (c, Some(n), o),
            _ => return Ok(()),
        };
        if payload.is_empty() {
            if let Some(uid) = self.config_topics.remove(topic) {
                if let Some(m) = self.entities.remove(&uid) {
                    self.states.remove(&uid);
                    if let Some(list) = self.by_device.get_mut(&m.device_key) {
                        list.retain(|u| u != &uid);
                    }
                    self.rebuild_routes();
                    self.announce_device(&m.device_key).await?;
                }
            }
            return Ok(());
        }
        let m = match Mapped::from_config(component, node, object, payload) {
            Ok(m) => m,
            Err(e) => {
                tracing::debug!(topic, "skipping: {e}");
                return Ok(());
            }
        };
        let uid = m.uid.clone();
        let key = m.device_key.clone();
        let topics: Vec<String> = m.subscriptions().into_iter().map(|(t, _)| t).collect();
        tracing::info!(entity = uid, kind = ?m.component, "discovered");
        self.config_topics.insert(topic.to_string(), uid.clone());
        let list = self.by_device.entry(key.clone()).or_default();
        if !list.contains(&uid) {
            list.push(uid.clone());
        }
        self.entities.insert(uid.clone(), m);
        self.states.entry(uid.clone()).or_default();
        self.rebuild_routes();
        self.announce_device(&key).await?;
        // Report what we know so the entity doesn't sit at "unknown" for optimistic devices.
        let m = &self.entities[&uid];
        self.h2.set_state(&uid, m.report(&self.states[&uid]), None).await?;
        for t in topics {
            self.subscribe(&t).await;
        }
        Ok(())
    }

    async fn on_message(&mut self, topic: &str, payload: &[u8]) -> Result<()> {
        if topic.starts_with(&self.prefix) && topic.ends_with("/config") {
            return self.on_config(topic, payload).await;
        }
        let Some(routes) = self.routes.get(topic).cloned() else { return Ok(()) };
        let text = String::from_utf8_lossy(payload);
        for (uid, role) in routes {
            let (Some(m), Some(st)) = (self.entities.get(&uid), self.states.get_mut(&uid)) else { continue };
            if m.on_message(role, &text, st) {
                let attrs = Some(st.attrs.clone());
                self.h2.set_state(&uid, m.report(st), attrs).await?;
            }
        }
        Ok(())
    }

    async fn on_command(&mut self, cmd: Command) {
        let (Some(m), Some(st)) = (self.entities.get(&cmd.unique_id), self.states.get_mut(&cmd.unique_id)) else {
            return cmd.fail("unknown entity").await;
        };
        let before = st.clone();
        match m.command(&cmd.service, &cmd.data, st) {
            Ok(publishes) => {
                for (t, p) in publishes {
                    if let Err(e) = self.devices.publish(t, QoS::AtLeastOnce, false, p).await {
                        return cmd.fail(format!("publish failed: {e}")).await;
                    }
                }
                if *st != before {
                    let attrs = Some(st.attrs.clone());
                    let _ = self.h2.set_state(&cmd.unique_id, m.report(st), attrs).await;
                }
                cmd.ok().await
            }
            Err(e) => cmd.fail(e).await,
        }
    }
}

pub async fn run(settings: Settings) -> Result<()> {
    let (h2, mut commands) = Integration::connect(Options { name: NAME.into(), ..settings.device_broker.clone() }).await?;

    let o = &settings.device_broker;
    let mut mo = MqttOptions::new(format!("h2-discovery-devices-{}", std::process::id()), o.host.clone(), o.port);
    mo.set_keep_alive(Duration::from_secs(30));
    mo.set_max_packet_size(512 * 1024, 64 * 1024);
    if let (Some(u), Some(p)) = (&o.username, &o.password) {
        mo.set_credentials(u.clone(), p.clone());
    }
    let (devices, mut eventloop) = AsyncClient::new(mo, 256);
    let (tx, mut rx) = mpsc::channel::<Input>(1024);
    tokio::spawn(async move {
        let mut backoff = Duration::from_millis(250);
        loop {
            match eventloop.poll().await {
                Ok(Event::Incoming(Packet::ConnAck(_))) => {
                    backoff = Duration::from_millis(250);
                    if tx.send(Input::Connected).await.is_err() {
                        return;
                    }
                }
                Ok(Event::Incoming(Packet::Publish(p))) => {
                    if tx.send(Input::Mqtt(p.topic.clone(), p.payload.to_vec())).await.is_err() {
                        return;
                    }
                }
                Ok(_) => {}
                Err(e) => {
                    tracing::warn!(error = %e, "device broker connection lost; retrying in {:?}", backoff);
                    tokio::time::sleep(backoff).await;
                    backoff = (backoff * 2).min(Duration::from_secs(30));
                }
            }
        }
    });

    let mut b = Bridge {
        h2: h2.clone(),
        devices,
        prefix: settings.prefix.clone(),
        entities: HashMap::new(),
        states: HashMap::new(),
        routes: HashMap::new(),
        config_topics: HashMap::new(),
        by_device: BTreeMap::new(),
        subscribed: HashSet::new(),
    };

    loop {
        tokio::select! {
            input = rx.recv() => match input {
                Some(Input::Connected) => {
                    tracing::info!(prefix = %b.prefix, "listening for MQTT discovery");
                    // Re-subscribe everything after a reconnect.
                    let topics: Vec<String> = b.subscribed.drain().collect();
                    b.subscribe(&format!("{}/+/+/config", b.prefix)).await;
                    b.subscribe(&format!("{}/+/+/+/config", b.prefix)).await;
                    for t in topics {
                        b.subscribe(&t).await;
                    }
                }
                Some(Input::Mqtt(topic, payload)) => {
                    if let Err(e) = b.on_message(&topic, &payload).await {
                        tracing::warn!(topic, error = %e, "failed to handle message");
                    }
                }
                None => break,
            },
            cmd = commands.next() => match cmd {
                Some(cmd) => b.on_command(cmd).await,
                None => break,
            },
            _ = tokio::signal::ctrl_c() => break,
        }
    }
    h2.shutdown().await
}
