//! Embedded MQTT broker and the bridge between MQTT integrations and the core.
//!
//! Integration protocol (see docs/protocol.md):
//!   h2/<integration>/status                    "online" | "offline" (retained, LWT)
//!   h2/<integration>/discovery/<device_uid>    Announcement JSON (retained); empty = remove
//!   h2/<integration>/state/<entity_uid>        StateReport JSON
//!   h2/<integration>/event/<entity_uid>        {"event": "...", "data": {...}}
//!   h2/<integration>/command/<entity_uid>      core -> integration Command JSON
//!   h2/<integration>/result                    {"id": n, "ok": bool, "error": "..."}

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use rumqttc::{AsyncClient, Event as MqttEvent, MqttOptions, Packet, QoS};
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};

use crate::integration::{self, Announcement, StateReport};
use crate::services::Reply;
use crate::state::Event;
use crate::App;

/// How the core (and supervised integrations) reach the broker.
#[derive(Debug, Clone)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
}

pub const CORE_USER: &str = "hydrogen";

/// Broker users live in `<data>/mqtt_users.json` as {"user": "password"}.
/// The core's own user is created on first start.
pub fn load_users(data_dir: &Path) -> Result<HashMap<String, String>> {
    let path = data_dir.join("mqtt_users.json");
    let mut users: HashMap<String, String> = match std::fs::read_to_string(&path) {
        Ok(s) => serde_json::from_str(&s).with_context(|| format!("parsing {}", path.display()))?,
        Err(_) => HashMap::new(),
    };
    if !users.contains_key(CORE_USER) {
        users.insert(CORE_USER.into(), crate::util::random_token()[..32].to_string());
        std::fs::write(&path, serde_json::to_string_pretty(&users)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
    }
    Ok(users)
}

/// Start the embedded broker on its own threads. Sizes are kept small: commit-log
/// segments are what the broker buffers per subscription filter.
pub fn start_broker(bind: SocketAddr, users: Option<HashMap<String, String>>) -> Result<()> {
    use rumqttd::{Broker, Config, ConnectionSettings, RouterConfig, ServerSettings};
    let connections = ConnectionSettings {
        connection_timeout_ms: 10_000,
        max_payload_size: 256 * 1024,
        max_inflight_count: 100,
        auth: users,
        external_auth: None,
        dynamic_filters: true,
    };
    let server = ServerSettings {
        name: "h2".into(),
        listen: bind,
        tls: None,
        next_connection_delay_ms: 1,
        connections,
    };
    let config = Config {
        id: 0,
        router: RouterConfig {
            max_connections: 256,
            max_outgoing_packet_count: 200,
            max_segment_size: 128 * 1024,
            max_segment_count: 2,
            ..Default::default()
        },
        v4: Some(HashMap::from([("1".to_string(), server)])),
        ..Default::default()
    };
    // Bind check first so a port clash is reported instead of panicking in the broker thread.
    std::net::TcpListener::bind(bind).with_context(|| format!("MQTT broker cannot bind {bind}"))?;
    std::thread::Builder::new().name("mqtt-broker".into()).stack_size(256 * 1024).spawn(move || {
        let mut broker = Broker::new(config);
        if let Err(e) = broker.start() {
            tracing::error!(error = %e, "MQTT broker stopped");
        }
    })?;
    Ok(())
}

fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

#[derive(Deserialize)]
struct ResultMsg {
    id: u64,
    ok: bool,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    data: Value,
}

#[derive(Deserialize)]
struct EventMsg {
    event: String,
    #[serde(default)]
    data: Value,
}

type Pending = Arc<Mutex<HashMap<u64, (oneshot::Sender<Reply>, Instant)>>>;

struct Bridge {
    app: Arc<App>,
    client: AsyncClient,
    pending: Pending,
    /// Integrations whose hub channel we have registered.
    online: HashMap<String, ()>,
    /// States that arrived before their entity's discovery, keyed by (integration, uid).
    early: HashMap<(String, String), StateReport>,
}

impl Bridge {
    fn ensure_registered(&mut self, name: &str) {
        if self.online.contains_key(name) && self.app.hub.is_registered(name) {
            return;
        }
        self.online.insert(name.to_string(), ());
        let mut rx = self.app.hub.register(name);
        let (client, pending, app, name) = (self.client.clone(), self.pending.clone(), self.app.clone(), name.to_string());
        tokio::spawn(async move {
            while let Some((cmd, reply)) = rx.recv().await {
                {
                    let mut p = pending.lock().unwrap();
                    p.retain(|_, (tx, at)| !tx.is_closed() && at.elapsed() < Duration::from_secs(60));
                    p.insert(cmd.id, (reply, Instant::now()));
                }
                // Commands without an entity are integration actions.
                let (topic, payload) = if cmd.entity_id.is_empty() {
                    (format!("h2/{name}/action"), serde_json::to_vec(&serde_json::json!({"id": cmd.id, "action": cmd.service, "data": cmd.data})).unwrap_or_default())
                } else {
                    (format!("h2/{name}/command/{}", cmd.unique_id), serde_json::to_vec(&cmd).unwrap_or_default())
                };
                app.metrics.mqtt_messages_out.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if let Err(e) = client.publish(topic, QoS::AtLeastOnce, false, payload).await {
                    if let Some((tx, _)) = pending.lock().unwrap().remove(&cmd.id) {
                        let _ = tx.send(Err(format!("MQTT publish failed: {e}")));
                    }
                }
            }
        });
    }

    async fn handle(&mut self, topic: &str, payload: &[u8]) -> Result<()> {
        let mut parts = topic.splitn(4, '/');
        let (Some("h2"), Some(name), Some(kind)) = (parts.next(), parts.next(), parts.next()) else { return Ok(()) };
        if !valid_name(name) {
            anyhow::bail!("invalid integration name {name:?}");
        }
        let rest = parts.next().unwrap_or("");
        match kind {
            "status" => {
                let online = payload == b"online";
                if online {
                    self.ensure_registered(name);
                } else {
                    self.online.remove(name);
                    self.app.hub.unregister(name);
                    integration::mark_unavailable(&self.app, name);
                }
                tracing::info!(integration = name, online, "integration status");
                self.app.bus.send(Event::Integration { name: name.to_string(), online });
            }
            "discovery" => {
                if payload.is_empty() {
                    // Device removed by the integration.
                    if let Some(dev) = self.app.registry.devices().into_iter().find(|d| d.integration == name && d.unique_id == rest) {
                        for e in self.app.registry.delete_device(&dev.id).await? {
                            self.app.states.remove(&e);
                        }
                    }
                    return Ok(());
                }
                let a: Announcement = serde_json::from_slice(payload).context("bad discovery payload")?;
                let entities = integration::announce(&self.app, name, a).await?;
                self.ensure_registered(name);
                for e in entities {
                    if let Some(r) = self.early.remove(&(name.to_string(), e.unique_id.clone())) {
                        integration::report_state(&self.app, name, &e.unique_id, r)?;
                    }
                }
            }
            "state" => {
                let r: StateReport = serde_json::from_slice(payload).context("bad state payload")?;
                if self.app.registry.entity_by_unique(name, rest).is_none() {
                    if self.early.len() < 2048 {
                        self.early.insert((name.to_string(), rest.to_string()), r);
                    }
                    return Ok(());
                }
                integration::report_state(&self.app, name, rest, r)?;
            }
            "event" => {
                let m: EventMsg = serde_json::from_slice(payload).context("bad event payload")?;
                integration::report_event(&self.app, name, rest, m.event, m.data)?;
            }
            "result" => {
                let m: ResultMsg = serde_json::from_slice(payload).context("bad result payload")?;
                if let Some((tx, _)) = self.pending.lock().unwrap().remove(&m.id) {
                    let _ = tx.send(if m.ok { Ok(m.data) } else { Err(m.error.unwrap_or_else(|| "failed".into())) });
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// Connect the core to the broker and process integration traffic until shutdown.
pub async fn run_bridge(app: Arc<App>, ep: Endpoint) {
    let mut opts = MqttOptions::new(format!("hydrogen-core-{}", std::process::id()), ep.host.clone(), ep.port);
    opts.set_keep_alive(Duration::from_secs(30));
    opts.set_max_packet_size(512 * 1024, 512 * 1024);
    opts.set_clean_session(true);
    if let (Some(u), Some(p)) = (&ep.username, &ep.password) {
        opts.set_credentials(u.clone(), p.clone());
    }
    let (client, mut eventloop) = AsyncClient::new(opts, 128);

    // Decouple network polling from processing: processing awaits the database,
    // and the event loop must keep running for pings and acks.
    let (tx, mut rx) = mpsc::channel::<(String, Vec<u8>)>(1024);
    let mut bridge = Bridge {
        app: app.clone(),
        client: client.clone(),
        pending: Arc::new(Mutex::new(HashMap::new())),
        online: HashMap::new(),
        early: HashMap::new(),
    };
    let processor_app = app.clone();
    tokio::spawn(async move {
        while let Some((topic, payload)) = rx.recv().await {
            processor_app.metrics.mqtt_messages_in.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if let Err(e) = bridge.handle(&topic, &payload).await {
                tracing::warn!(topic, error = %e, "rejected integration message");
            }
        }
    });

    let mut backoff = Duration::from_millis(250);
    loop {
        let ev = tokio::select! {
            ev = eventloop.poll() => ev,
            _ = app.shutdown.cancelled() => {
                let _ = client.disconnect().await;
                return;
            }
        };
        match ev {
            Ok(MqttEvent::Incoming(Packet::ConnAck(_))) => {
                backoff = Duration::from_millis(250);
                tracing::info!(host = %ep.host, port = ep.port, "connected to MQTT broker");
                for t in ["h2/+/status", "h2/+/discovery/+", "h2/+/state/+", "h2/+/event/+", "h2/+/result"] {
                    if let Err(e) = client.subscribe(t, QoS::AtLeastOnce).await {
                        tracing::error!(error = %e, "subscribe failed");
                    }
                }
            }
            Ok(MqttEvent::Incoming(Packet::Publish(p))) => {
                if tx.send((p.topic.clone(), p.payload.to_vec())).await.is_err() {
                    return;
                }
            }
            Ok(_) => {}
            Err(e) => {
                tracing::warn!(error = %e, "MQTT connection error; retrying in {:?}", backoff);
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(Duration::from_secs(30));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert!(valid_name("mqtt-discovery"));
        assert!(valid_name("hue_2"));
        assert!(!valid_name("Hue"));
        assert!(!valid_name(""));
        assert!(!valid_name("a/b"));
    }
}
