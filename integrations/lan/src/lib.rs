//! Local network discovery.
//!
//! Browses mDNS for devices with an open local API, announces what it finds and keeps
//! it in sync by polling. No cloud accounts and no pairing:
//!
//! - Shelly Gen1 (`_http._tcp`, instance `shelly…`) and Gen2+ (`_shelly._tcp`):
//!   relays, dimmers, RGBW, rollers, power meters, temperature and humidity
//! - WLED (`_wled._tcp`)
//! - Elgato Key Light / Ring Light / Light Strip (`_elg._tcp`)
//!
//! Hosts that mDNS can't reach (other subnets, Docker bridge networks) can be listed
//! in `H2_LAN_HOSTS`, e.g. `192.168.1.20,192.168.1.21:8080`.

pub mod elgato;
pub mod http;
pub mod mdns;
pub mod shelly;
pub mod wled;

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::time::Duration;

use anyhow::Result;
use hydrogen_sdk::{Device, EntityInfo, Integration, Options};
use serde_json::{json, Map, Value};
use tokio::sync::mpsc;

pub const NAME: &str = "lan";

/// Poll failures in a row before a device's entities are marked unavailable.
const MAX_FAILURES: u32 = 3;

const SERVICES: &[&str] = &["_shelly._tcp.local", "_http._tcp.local", "_wled._tcp.local", "_elg._tcp.local"];

#[derive(Debug, Clone)]
pub struct Settings {
    pub opts: Options,
    /// Hosts to probe directly, in addition to what mDNS finds.
    pub hosts: Vec<String>,
    pub poll: Duration,
    pub scan: Duration,
    /// Turn mDNS browsing off (only `hosts` are used).
    pub mdns: bool,
}

impl Settings {
    pub fn from_env() -> Self {
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        let secs = |k: &str, d: u64| Duration::from_secs(env(k).and_then(|v| v.parse().ok()).unwrap_or(d).max(1));
        Self {
            opts: Options::from_env(NAME),
            hosts: env("H2_LAN_HOSTS").map(|h| h.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()).unwrap_or_default(),
            poll: secs("H2_LAN_POLL_SECS", 10),
            scan: secs("H2_LAN_SCAN_SECS", 300),
            mdns: env("H2_LAN_MDNS").is_none_or(|v| !matches!(v.as_str(), "0" | "false" | "off")),
        }
    }
}

/// How a device is driven. Cheap to clone into per-request tasks.
#[derive(Debug, Clone)]
pub enum Driver {
    Shelly1(shelly::Gen1),
    Shelly2,
    Wled,
    Elgato,
}

impl Driver {
    async fn poll(&self, addr: SocketAddr) -> Result<Vec<Update>> {
        match self {
            Driver::Shelly1(_) => shelly::gen1_poll(addr).await,
            Driver::Shelly2 => shelly::gen2_poll(addr).await,
            Driver::Wled => wled::poll(addr).await,
            Driver::Elgato => elgato::poll(addr).await,
        }
    }

    async fn command(&self, addr: SocketAddr, key: &str, service: &str, data: &Value) -> Result<()> {
        match self {
            Driver::Shelly1(d) => shelly::gen1_command(d, addr, key, service, data).await,
            Driver::Shelly2 => shelly::gen2_command(addr, key, service, data).await,
            Driver::Wled => wled::command(addr, service, data).await,
            Driver::Elgato => elgato::command(addr, service, data).await,
        }
    }
}

/// A device found on the network. Entity `unique_id`s are channel keys local to the
/// device (`relay-0`, `light`); they are prefixed with the device id when announced.
#[derive(Debug)]
pub struct Found {
    pub device: Device,
    pub entities: Vec<EntityInfo>,
    pub driver: Driver,
}

/// A state reading for one channel of a device.
#[derive(Debug, Clone, PartialEq)]
pub struct Update {
    pub key: String,
    pub state: Value,
    pub attrs: Map<String, Value>,
}

impl Update {
    pub fn new(key: String, state: Value, attrs: Map<String, Value>) -> Self {
        Self { key, state, attrs }
    }
}

/// Device percent (0–100) to Hydrogen brightness (0–255).
pub fn brightness_from_pct(p: f64) -> i64 {
    (p.clamp(0.0, 100.0) * 255.0 / 100.0).round() as i64
}

/// Hydrogen brightness (0–255) to device percent, never 0 so "on" stays on.
pub fn pct_from_brightness(b: f64) -> i64 {
    (b.clamp(0.0, 255.0) * 100.0 / 255.0).round().max(1.0) as i64
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hint {
    Shelly,
    Wled,
    Elgato,
    /// A manually listed host: try everything.
    Any,
}

/// Which driver an mDNS service belongs to, if any.
fn hint_for(s: &mdns::Service) -> Option<Hint> {
    match s.service.as_str() {
        "_shelly._tcp.local" => Some(Hint::Shelly),
        "_http._tcp.local" if s.instance.starts_with("shelly") => Some(Hint::Shelly),
        "_wled._tcp.local" => Some(Hint::Wled),
        "_elg._tcp.local" => Some(Hint::Elgato),
        _ => None,
    }
}

async fn probe(addr: SocketAddr, hint: Hint) -> Result<Found> {
    match hint {
        Hint::Shelly => shelly::probe(addr).await,
        Hint::Wled => wled::probe(addr).await,
        Hint::Elgato => elgato::probe(addr).await,
        Hint::Any => {
            // A host given with an explicit port gets every driver on that port.
            let elgato_addr = if addr.port() == 80 { SocketAddr::new(addr.ip(), elgato::PORT) } else { addr };
            if let Ok(f) = shelly::probe(addr).await {
                return Ok(f);
            }
            if let Ok(f) = wled::probe(addr).await {
                return Ok(f);
            }
            elgato::probe(elgato_addr).await.map_err(|_| anyhow::anyhow!("no supported device answered at {addr}"))
        }
    }
}

fn manual_addr(host: &str) -> Option<SocketAddr> {
    let with_port = if host.contains(':') { host.to_string() } else { format!("{host}:80") };
    with_port.to_socket_addrs().ok()?.next()
}

enum Event {
    Candidates(Vec<(SocketAddr, Hint)>),
    Probed(SocketAddr, Hint, Result<Found>),
    Polled(String, Result<Vec<Update>>),
    Repoll(String),
}

struct Dev {
    addr: SocketAddr,
    driver: Driver,
    keys: HashSet<String>,
    failures: u32,
    polling: bool,
}

fn entity_uid(dev: &str, key: &str) -> String {
    format!("{dev}-{key}")
}

pub async fn run(s: Settings) -> Result<()> {
    let (h2, mut commands) = Integration::connect(s.opts.clone()).await?;
    let (tx, mut rx) = mpsc::channel::<Event>(64);
    tokio::spawn(scan_loop(s.clone(), tx.clone()));

    let mut devices: HashMap<String, Dev> = HashMap::new();
    let mut entities: HashMap<String, (String, String)> = HashMap::new();
    let mut probing: HashSet<SocketAddr> = HashSet::new();
    let mut warned: HashSet<SocketAddr> = HashSet::new();
    let mut tick = tokio::time::interval(s.poll);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    let spawn_poll = |uid: &str, d: &mut Dev| {
        if d.polling {
            return;
        }
        d.polling = true;
        let (uid, driver, addr, tx) = (uid.to_string(), d.driver.clone(), d.addr, tx.clone());
        tokio::spawn(async move {
            let r = driver.poll(addr).await;
            let _ = tx.send(Event::Polled(uid, r)).await;
        });
    };

    loop {
        tokio::select! {
            ev = rx.recv() => {
                let Some(ev) = ev else { break };
                match ev {
                    Event::Candidates(list) => {
                        for (addr, hint) in list {
                            // Healthy devices at this address are already known.
                            let known = devices.values().any(|d| d.addr.ip() == addr.ip() && d.failures < MAX_FAILURES);
                            if known || !probing.insert(addr) {
                                continue;
                            }
                            let tx = tx.clone();
                            tokio::spawn(async move {
                                let r = probe(addr, hint).await;
                                let _ = tx.send(Event::Probed(addr, hint, r)).await;
                            });
                        }
                    }
                    Event::Probed(addr, hint, Err(e)) => {
                        probing.remove(&addr);
                        // Report once per address: hosts the user listed, or devices we know but can't use.
                        let msg = e.to_string();
                        if (hint == Hint::Any || msg.contains("password")) && warned.insert(addr) {
                            tracing::warn!(%addr, error = %msg, "device not added");
                        } else {
                            tracing::debug!(%addr, error = %msg, "probe failed");
                        }
                    }
                    Event::Probed(addr, _, Ok(found)) => {
                        probing.remove(&addr);
                        warned.remove(&addr);
                        let uid = found.device.unique_id.clone();
                        if let Some(d) = devices.get_mut(&uid) {
                            if d.addr != addr {
                                tracing::info!(device = %uid, from = %d.addr, to = %addr, "device moved");
                            }
                            d.addr = addr;
                            d.driver = found.driver;
                            spawn_poll(&uid, d);
                            continue;
                        }
                        let keys: HashSet<String> = found.entities.iter().map(|e| e.unique_id.clone()).collect();
                        let announced: Vec<EntityInfo> = found
                            .entities
                            .into_iter()
                            .map(|mut e| {
                                e.unique_id = entity_uid(&uid, &e.unique_id);
                                e
                            })
                            .collect();
                        tracing::info!(device = %uid, name = %found.device.name, %addr, entities = announced.len(), "found");
                        if let Err(e) = h2.announce(Some(found.device), announced).await {
                            tracing::warn!(device = %uid, error = %e, "announce failed");
                            continue;
                        }
                        for k in &keys {
                            entities.insert(entity_uid(&uid, k), (uid.clone(), k.clone()));
                        }
                        let mut d = Dev { addr, driver: found.driver, keys, failures: 0, polling: false };
                        spawn_poll(&uid, &mut d);
                        devices.insert(uid, d);
                    }
                    Event::Polled(uid, r) => {
                        let Some(d) = devices.get_mut(&uid) else { continue };
                        d.polling = false;
                        match r {
                            Ok(updates) => {
                                if d.failures >= MAX_FAILURES {
                                    tracing::info!(device = %uid, "device is back");
                                }
                                d.failures = 0;
                                for u in updates.into_iter().filter(|u| d.keys.contains(&u.key)) {
                                    let attrs = (!u.attrs.is_empty()).then_some(u.attrs);
                                    h2.set_state(&entity_uid(&uid, &u.key), u.state, attrs).await?;
                                }
                            }
                            Err(e) => {
                                d.failures += 1;
                                if d.failures == MAX_FAILURES {
                                    tracing::warn!(device = %uid, addr = %d.addr, error = %e, "device unreachable");
                                    for k in &d.keys {
                                        h2.set_state(&entity_uid(&uid, k), json!("unavailable"), None).await?;
                                    }
                                }
                            }
                        }
                    }
                    Event::Repoll(uid) => {
                        if let Some(d) = devices.get_mut(&uid) {
                            spawn_poll(&uid, d);
                        }
                    }
                }
            }
            cmd = commands.next() => {
                let Some(cmd) = cmd else { break };
                let Some((uid, key)) = entities.get(&cmd.unique_id).cloned() else {
                    cmd.fail("unknown entity").await;
                    continue;
                };
                let Some(d) = devices.get(&uid) else {
                    cmd.fail("unknown device").await;
                    continue;
                };
                let (driver, addr, tx) = (d.driver.clone(), d.addr, tx.clone());
                tokio::spawn(async move {
                    match driver.command(addr, &key, &cmd.service, &cmd.data).await {
                        Ok(()) => cmd.ok().await,
                        Err(e) => cmd.fail(e.to_string()).await,
                    }
                    // Devices take a moment to settle (dimmer ramps, covers starting).
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    let _ = tx.send(Event::Repoll(uid)).await;
                });
            }
            _ = tick.tick() => {
                for (uid, d) in devices.iter_mut() {
                    spawn_poll(uid, d);
                }
            }
            _ = tokio::signal::ctrl_c() => break,
        }
    }
    h2.shutdown().await
}

async fn scan_loop(s: Settings, tx: mpsc::Sender<Event>) {
    let manual: Vec<SocketAddr> = s
        .hosts
        .iter()
        .filter_map(|h| {
            let a = manual_addr(h);
            if a.is_none() {
                tracing::warn!(host = %h, "cannot resolve host in H2_LAN_HOSTS");
            }
            a
        })
        .collect();
    if !s.mdns && manual.is_empty() {
        tracing::warn!("mDNS is off and H2_LAN_HOSTS is empty; nothing to look for");
        return;
    }
    let mut first = true;
    loop {
        let mut found: Vec<(SocketAddr, Hint)> = manual.iter().map(|a| (*a, Hint::Any)).collect();
        if s.mdns {
            match mdns::browse(SERVICES, Duration::from_secs(3)).await {
                Ok(services) => {
                    let mut seen = HashSet::<IpAddr>::new();
                    for svc in &services {
                        if let Some(h) = hint_for(svc) {
                            if seen.insert(svc.addr.ip()) {
                                found.push((svc.addr, h));
                            }
                        }
                    }
                    if first {
                        tracing::info!(candidates = seen.len(), "network scan done");
                    }
                }
                Err(e) => tracing::warn!(error = %e, "mDNS browse failed"),
            }
        }
        if tx.send(Event::Candidates(found)).await.is_err() {
            return;
        }
        // Look again soon after start, when devices are often still booting, then settle.
        let wait = if first { s.scan.min(Duration::from_secs(30)) } else { s.scan };
        first = false;
        tokio::time::sleep(wait).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brightness_round_trip() {
        assert_eq!(brightness_from_pct(100.0), 255);
        assert_eq!(brightness_from_pct(50.0), 128);
        assert_eq!(pct_from_brightness(255.0), 100);
        assert_eq!(pct_from_brightness(1.0), 1);
        assert_eq!(pct_from_brightness(0.0), 1);
    }

    #[test]
    fn hints() {
        let svc = |service: &str, instance: &str| mdns::Service {
            service: service.into(),
            instance: instance.into(),
            addr: "10.0.0.2:80".parse().unwrap(),
            txt: Default::default(),
        };
        assert_eq!(hint_for(&svc("_http._tcp.local", "shelly1pm-a4cf12")), Some(Hint::Shelly));
        assert_eq!(hint_for(&svc("_http._tcp.local", "my printer")), None);
        assert_eq!(hint_for(&svc("_wled._tcp.local", "shelf")), Some(Hint::Wled));
        assert_eq!(manual_addr("127.0.0.1"), Some("127.0.0.1:80".parse().unwrap()));
        assert_eq!(manual_addr("127.0.0.1:8080"), Some("127.0.0.1:8080".parse().unwrap()));
    }
}
