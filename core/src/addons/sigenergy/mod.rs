//! Sigenergy plant monitoring. Only Modbus TCP function 04 (read input registers).
use super::{Addon, Settings, Values};
use crate::{
    api::{ApiError, ApiResult, AppState},
    db,
    integration::{self, Announcement},
    model::EntityKind,
    registry::{DeviceSpec, EntitySpec},
    state::AttrMode,
};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{net::Ipv4Addr, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};

const KEY: &str = "sigenergy.config";
const SOURCE: &str = "local:sigenergy";
#[derive(Clone, Serialize, Deserialize)]
pub struct Config {
    host: Ipv4Addr,
    port: u16,
    charger: Option<u8>,
    enabled: bool,
}
pub(super) fn config(values: &Values) -> ApiResult<Config> {
    let invalid = || {
        ApiError::bad_request(
            "Use a private LAN IPv4 address, port 1–65535 and optional charger ID 1–246",
        )
    };
    let c = Config {
        host: values
            .get("host")
            .ok_or_else(invalid)?
            .parse()
            .map_err(|_| invalid())?,
        port: values
            .get("port")
            .map_or("502", String::as_str)
            .parse()
            .map_err(|_| invalid())?,
        charger: values
            .get("charger")
            .map(|v| v.parse())
            .transpose()
            .map_err(|_| invalid())?,
        enabled: true,
    };
    if !c.host.is_private() || c.port == 0 || c.charger.is_some_and(|id| !(1..=246).contains(&id)) {
        return Err(invalid());
    }
    Ok(c)
}

pub(super) async fn check(values: &Values) -> ApiResult<()> {
    poll(&config(values)?, &mut None)
        .await
        .map_err(|e| ApiError::bad_request(connection_error(&e)))?;
    Ok(())
}

pub(super) async fn migrate(root: &std::path::Path, db: &db::Db) -> Result<()> {
    let saved = db::kv_get(db, "addon:sigenergy").await?.is_some();
    let legacy = if saved {
        None
    } else {
        db::kv_get_json::<Config>(db, KEY).await?
    };
    if !saved && legacy.is_none() {
        return Ok(());
    }
    if !root.join("sigenergy/addon.json").is_file() {
        super::marketplace::unpack_native(root)?;
    }
    if let Some(c) = legacy {
        let mut values = Values::from([
            ("host".into(), c.host.to_string()),
            ("port".into(), c.port.to_string()),
        ]);
        if let Some(id) = c.charger {
            values.insert("charger".into(), id.to_string());
        }
        db::kv_set_json(
            db,
            "addon:sigenergy",
            &Settings {
                enabled: c.enabled,
                values,
            },
        )
        .await?;
    }
    Ok(())
}

fn connection_error(error: &anyhow::Error) -> String {
    #[cfg(target_os = "macos")]
    if let Some(io) = error.downcast_ref::<std::io::Error>() {
        if matches!(io.raw_os_error(), Some(65 | 13 | 1)) {
            return format!("Hydrogen cannot reach the local network ({io}). Check System Settings → Privacy & Security → Local Network on the Mac running Hydrogen, then retry.");
        }
    }
    format!("Sigenergy connection failed. {error:#}")
}

async fn read(
    stream: &mut TcpStream,
    unit: u8,
    address: u16,
    count: u8,
) -> Result<Option<Vec<u8>>> {
    // One outstanding request. Use the register address as the transaction ID.
    let [hi, lo] = address.to_be_bytes();
    stream
        .write_all(&[hi, lo, 0, 0, 0, 6, unit, 4, hi, lo, 0, count])
        .await?;
    let mut header = [0; 7];
    stream.read_exact(&mut header).await?;
    ensure!(
        header[..5] == [hi, lo, 0, 0, 0]
            && header[6] == unit
            && (header[5] == 3 || header[5] == 3 + count * 2),
        "Invalid Modbus header"
    );
    let mut data = vec![0; header[5] as usize - 1];
    stream.read_exact(&mut data).await?;
    if data[0] == 0x84 && data.len() == 2 {
        return Ok(None);
    }
    ensure!(
        data[0] == 4 && data[1] == count * 2 && data.len() == 2 + count as usize * 2,
        "Unsupported register block"
    );
    Ok(Some(data.split_off(2)))
}

fn power(bytes: &[u8]) -> Option<i64> {
    let watts = i32::from_be_bytes(bytes.get(..4)?.try_into().ok()?);
    (!matches!(watts, i32::MIN | i32::MAX)).then_some(i64::from(watts))
}
fn kw(w: Option<i64>) -> Value {
    json!(w.map(|n| n as f64 / 1000.))
}
fn decode(data: &[u8]) -> Vec<Value> {
    // Plant block begins at 30003. Positive grid = import, positive ESS = charging.
    let word = |i: usize| u16::from_be_bytes([data[i], data[i + 1]]);
    let mode = match word(0) {
        0 => "Self-consumption",
        1 => "AI mode",
        2 => "Time of use",
        5 => "Full feed-in",
        7 => "Remote EMS",
        9 => "Custom",
        _ => "unknown",
    };
    let grid = if word(2) == 1 {
        power(&data[4..])
    } else {
        None
    };
    let status = match word(12) {
        0 => "On grid",
        1 | 2 => "Off grid",
        _ => "unknown",
    };
    let soc = word(22);
    let load = power(&data[56..])
        .zip(grid)
        .map(|(plant, g)| (plant + g).max(0));
    vec![
        kw(power(&data[64..])),
        kw(load),
        kw(grid),
        kw(power(&data[68..])),
        json!((soc <= 1000).then_some(soc as f64 / 10.)),
        json!(status),
        json!(mode),
    ]
}
const FIELDS: &[(&str, &str, &str)] = &[
    ("solar", "Solar power", "kW"),
    ("home", "Home demand", "kW"),
    ("grid", "Grid power", "kW"),
    ("battery", "Battery power", "kW"),
    ("soc", "Battery level", "%"),
    ("status", "Grid status", ""),
    ("mode", "Operating mode", ""),
    ("solar_total", "Solar production", "kWh"),
    ("charge_total", "Battery charge", "kWh"),
    ("discharge_total", "Battery discharge", "kWh"),
    ("import_total", "Grid import", "kWh"),
    ("export_total", "Grid export", "kWh"),
    ("charger", "AC charger", ""),
    ("ev", "Charging power", "kW"),
];
async fn poll(c: &Config, socket: &mut Option<TcpStream>) -> Result<Vec<Value>> {
    let raw = timeout(Duration::from_secs(4), async {
        if socket.is_none() {
            *socket = Some(
                TcpStream::connect((c.host, c.port))
                    .await
                    .context("TCP connection failed")?,
            );
        }
        read(socket.as_mut().unwrap(), 247, 30003, 36)
            .await
            .context("Reading plant unit 247 failed")
    })
    .await
    .context("No reply within four seconds")??
    .ok_or_else(|| anyhow::anyhow!("Plant refused Modbus request"))?;
    Ok(decode(&raw))
}
async fn optional(socket: &mut Option<TcpStream>, unit: u8, start: u16, n: u8) -> Option<Vec<u8>> {
    match timeout(
        Duration::from_secs(2),
        read(socket.as_mut()?, unit, start, n),
    )
    .await
    {
        Ok(Ok(bytes)) => bytes,
        _ => {
            *socket = None;
            None
        }
    }
}
async fn sample(c: &Config, socket: &mut Option<TcpStream>) -> Result<Vec<Value>> {
    let mut values = poll(c, socket).await?;
    values.resize(FIELDS.len(), Value::Null);
    if let Some(id) = c.charger {
        if let Some(data) = optional(socket, id, 32000, 5).await {
            let state = u16::from_be_bytes([data[0], data[1]]);
            values[12] = json!(match state {
                0 => "Starting",
                1 => "Unplugged",
                2 | 3 => "Connected",
                4 => "Ready",
                5 => "Charging",
                6 | 7 => "Fault",
                _ => "unknown",
            });
            values[13] = kw(power(&data[6..]));
        }
    }
    // Cumulative counters are optional on older firmware (protocol v2.7).
    if let Some(bytes) = optional(socket, 247, 30236, 32).await {
        for (i, offset) in [0, 16, 24, 48, 56].into_iter().enumerate() {
            let raw = u64::from_be_bytes(bytes[offset..offset + 8].try_into().unwrap());
            if raw != u64::MAX {
                values[7 + i] = json!(raw as f64 / 100.);
            }
        }
    }
    Ok(values)
}

async fn monitor(app: &AppState, c: &Config, addon: &Addon) -> Result<()> {
    let entities = FIELDS
        .iter()
        .take(if c.charger.is_some() { 14 } else { 12 })
        .map(|&(key, label, unit)| EntitySpec {
            unique_id: key.into(),
            name: format!("Sigenergy {label}"),
            object_id: Some(format!("sigenergy_{key}")),
            kind: EntityKind::Sensor,
            unit: (!unit.is_empty()).then(|| unit.into()),
            device_class: match unit {
                "kWh" => Some("energy".into()),
                "kW" => Some("power".into()),
                "%" => Some("battery".into()),
                _ => None,
            },
            device_unique_id: None,
            icon: None,
            capabilities: json!({}),
        })
        .collect();
    let device = Some(DeviceSpec {
        unique_id: "plant".into(),
        name: "Sigenergy".into(),
        manufacturer: Some("Sigenergy".into()),
        ..Default::default()
    });
    let sensors = integration::announce(app, SOURCE, Announcement { device, entities }).await?;
    let mut socket = None;
    loop {
        match sample(c, &mut socket).await {
            Ok(values) => {
                addon.status.send_replace("Running".into());
                for (sensor, value) in sensors.iter().zip(values) {
                    app.states.set(
                        &sensor.id,
                        if value.is_null() {
                            json!("unavailable")
                        } else {
                            value
                        },
                        None,
                        AttrMode::Replace,
                    );
                }
            }
            Err(_) => {
                addon.status.send_replace("Reconnecting".into());
                socket = None;
                integration::mark_unavailable(app, SOURCE);
            }
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

pub(super) async fn run(app: AppState, addon: std::sync::Arc<Addon>) {
    let mut enabled = addon.enabled.subscribe();
    loop {
        integration::mark_unavailable(&app, SOURCE);
        let active = *enabled.borrow_and_update();
        addon
            .status
            .send_replace(if active { "Connecting" } else { "Stopped" }.into());
        tokio::select! {
            _ = app.shutdown.cancelled() => return,
            _ = enabled.changed() => continue,
            _ = async {
                let c = config(&addon.settings.lock().await.values)?;
                monitor(&app, &c, &addon).await.map_err(|e| ApiError::bad_request(e.to_string()))
            }, if active => {
                addon.status.send_replace("Retrying".into());
                tokio::select! {
                    _ = app.shutdown.cancelled() => return,
                    _ = enabled.changed() => continue,
                    _ = tokio::time::sleep(Duration::from_secs(30)) => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn migrate_once_without_reenabling() {
        let db = db::open_memory().await.unwrap();
        let root = std::env::temp_dir().join(format!("h2-plant-{}", std::process::id()));
        migrate(&root, &db).await.unwrap();
        assert!(!root.exists());
        db::kv_set_json(
            &db,
            KEY,
            &json!({"host":"192.168.1.15","port":1502,"charger":7,"enabled":true}),
        )
        .await
        .unwrap();
        migrate(&root, &db).await.unwrap();
        assert!(root.join("sigenergy/addon.json").is_file());
        let mut settings: Settings = db::kv_get_json(&db, "addon:sigenergy")
            .await
            .unwrap()
            .unwrap();
        assert!(settings.enabled);
        let c = config(&settings.values).unwrap();
        assert_eq!((c.port, c.charger), (1502, Some(7)));
        settings.enabled = false;
        db::kv_set_json(&db, "addon:sigenergy", &settings)
            .await
            .unwrap();
        migrate(&root, &db).await.unwrap();
        assert!(
            !db::kv_get_json::<Settings>(&db, "addon:sigenergy")
                .await
                .unwrap()
                .unwrap()
                .enabled
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn settings_validation() {
        let mut v = Values::from([("host".into(), "192.168.1.15".into())]);
        assert_eq!(config(&v).unwrap().port, 502);
        for (key, value) in [("port", "0"), ("charger", "247"), ("host", "8.8.8.8")] {
            let mut bad = v.clone();
            bad.insert(key.into(), value.into());
            assert!(config(&bad).is_err());
        }
        v.clear();
        assert!(config(&v).is_err());
    }

    #[test]
    fn plant_registers() {
        let mut data = [0; 72];
        data[3] = 1;
        data[4..8].copy_from_slice(&(-1250i32).to_be_bytes());
        data[22..24].copy_from_slice(&556u16.to_be_bytes());
        data[56..60].copy_from_slice(&3000i32.to_be_bytes());
        data[64..68].copy_from_slice(&2500i32.to_be_bytes());
        data[68..].copy_from_slice(&(-500i32).to_be_bytes());
        assert_eq!(
            json!(decode(&data)),
            json!([2.5, 1.75, -1.25, -0.5, 55.6, "On grid", "Self-consumption"])
        );
        data[3] = 0;
        data[22..24].fill(255);
        data[68..].copy_from_slice(&i32::MIN.to_be_bytes());
        for i in [1, 2, 3, 4] {
            assert!(decode(&data)[i].is_null());
        }
    }
    #[tokio::test]
    async fn read_only_poll() {
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let c = Config {
            host: Ipv4Addr::LOCALHOST,
            port: server.local_addr().unwrap().port(),
            charger: Some(2),
            enabled: true,
        };
        let mock = tokio::spawn(async move {
            let (mut client, _) = server.accept().await.unwrap();
            for (unit, addr, n) in [(247, 30003u16, 36u8), (2, 32000, 5), (247, 30236, 32)] {
                let mut req = [0; 12];
                client.read_exact(&mut req).await.unwrap();
                let [hi, lo] = addr.to_be_bytes();
                assert_eq!(req, [hi, lo, 0, 0, 0, 6, unit, 4, hi, lo, 0, n]);
                let mut payload = vec![hi, lo, 0, 0, 0, 3 + n * 2, unit, 4, n * 2];
                payload.resize(9 + 2 * n as usize, 0);
                if unit == 2 {
                    payload[10] = 5;
                    payload[15..19].copy_from_slice(&7200i32.to_be_bytes());
                }
                if addr == 30236 {
                    payload[57..65].copy_from_slice(&123456u64.to_be_bytes());
                }
                client.write_all(&payload).await.unwrap();
            }
        });
        let result = sample(&c, &mut None).await.unwrap();
        mock.await.unwrap();
        assert_eq!(result[10], 1234.56);
        assert_eq!(result[12], "Charging");
        assert_eq!(result[13], 7.2);
    }
}
