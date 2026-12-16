//! Integration tests over a real embedded broker: the discovery bridge with a simulated
//! Zigbee2MQTT light, the reference integration, and integration offline handling.

use std::sync::Arc;
use std::time::Duration;

use hydrogen_core::config::MqttMode;
use hydrogen_core::services::{self, Target};
use hydrogen_core::{db, App, Config};
use hydrogen_sdk::{Device, EntityInfo, Integration, Kind, Options};
use rumqttc::{AsyncClient, Event, MqttOptions, Packet, QoS};
use serde_json::{json, Value};

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

async fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
    for _ in 0..250 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("timed out waiting for {what}");
}

struct Env {
    app: Arc<App>,
    port: u16,
    password: String,
    _dir: TempDir,
}

struct TempDir(std::path::PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn start() -> Env {
    let dir = std::env::temp_dir().join(format!("h2-mqtt-test-{}-{}", std::process::id(), free_port()));
    std::fs::create_dir_all(&dir).unwrap();
    let port = free_port();
    let config = Config {
        data_dir: dir.clone(),
        mqtt: MqttMode::Embedded { bind: format!("127.0.0.1:{port}").parse().unwrap() },
        persist_interval_ms: 50,
        ..Config::default()
    };
    let app = App::new(config, db::open_memory().await.unwrap()).await.unwrap();
    app.start().await.unwrap();
    let users: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("mqtt_users.json")).unwrap()).unwrap();
    let password = users["hydrogen"].as_str().unwrap().to_string();
    Env { app, port, password, _dir: TempDir(dir) }
}

impl Env {
    fn options(&self, name: &str) -> Options {
        Options::new(name, "127.0.0.1", self.port).credentials("hydrogen", self.password.clone())
    }

    async fn call(&self, domain: &str, service: &str, entity: &str, data: Value) -> Vec<services::CallResult> {
        let target = Target { entity_id: vec![entity.into()], area_id: vec![] };
        services::call(&self.app, domain, service, &target, data).await.unwrap()
    }

    fn state(&self, id: &str) -> Option<Value> {
        self.app.states.get(id).map(|s| s.value.clone())
    }

    fn attr(&self, id: &str, k: &str) -> Option<Value> {
        self.app.states.get(id).and_then(|s| s.attributes.get(k).cloned())
    }
}

/// A fake Zigbee2MQTT light: publishes its discovery config and echoes /set as state.
async fn fake_z2m_light(port: u16, password: String) {
    let mut mo = MqttOptions::new("fake-z2m", "127.0.0.1", port);
    mo.set_credentials("hydrogen", password);
    let (client, mut ev) = AsyncClient::new(mo, 32);
    let config = json!({
        "availability": [{"topic": "zigbee2mqtt/bridge/state", "value_template": "{{ value_json.state }}"}],
        "brightness": true, "brightness_scale": 254, "schema": "json", "name": null,
        "command_topic": "zigbee2mqtt/Desk Light/set", "state_topic": "zigbee2mqtt/Desk Light",
        "supported_color_modes": ["xy", "color_temp"],
        "device": {"identifiers": ["zigbee2mqtt_0xabc"], "manufacturer": "IKEA", "model": "TRADFRI bulb", "name": "Desk Light", "suggested_area": "Office"},
        "unique_id": "0xabc_light_zigbee2mqtt"
    });
    let mut state = json!({"state": "OFF", "brightness": 100});
    loop {
        match ev.poll().await {
            Ok(Event::Incoming(Packet::ConnAck(_))) => {
                client.subscribe("zigbee2mqtt/Desk Light/set", QoS::AtLeastOnce).await.unwrap();
                client.publish("zigbee2mqtt/bridge/state", QoS::AtLeastOnce, true, r#"{"state":"online"}"#).await.unwrap();
                client.publish("homeassistant/light/0xabc/light/config", QoS::AtLeastOnce, true, config.to_string()).await.unwrap();
                client.publish("zigbee2mqtt/Desk Light", QoS::AtLeastOnce, true, state.to_string()).await.unwrap();
            }
            Ok(Event::Incoming(Packet::Publish(p))) if p.topic == "zigbee2mqtt/Desk Light/set" => {
                let cmd: Value = serde_json::from_slice(&p.payload).unwrap();
                for (k, v) in cmd.as_object().unwrap() {
                    if k != "transition" {
                        state[k] = v.clone();
                    }
                }
                client.publish("zigbee2mqtt/Desk Light", QoS::AtLeastOnce, true, state.to_string()).await.unwrap();
            }
            Ok(_) => {}
            Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn discovery_bridge_controls_a_zigbee2mqtt_light() {
    let env = start().await;
    let settings = h2_mqtt_discovery::Settings { device_broker: env.options(h2_mqtt_discovery::NAME), prefix: "homeassistant".into() };
    tokio::spawn(h2_mqtt_discovery::run(settings));
    tokio::spawn(fake_z2m_light(env.port, env.password.clone()));

    let id = "light.desk_light";
    wait_for("light discovered", || env.state(id) == Some(json!("off"))).await;
    let e = env.app.registry.entity(id).unwrap();
    assert_eq!(e.capabilities["color"], "hs");
    let dev = env.app.registry.device(e.device_id.as_ref().unwrap()).unwrap();
    assert_eq!(dev.model.as_deref(), Some("TRADFRI bulb"));
    assert_eq!(env.app.registry.entity_area(&e).as_deref(), Some("office"));

    let r = env.call("light", "turn_on", id, json!({"brightness_pct": 50})).await;
    assert!(r[0].ok, "{:?}", r[0].error);
    wait_for("light on", || env.state(id) == Some(json!("on"))).await;
    let b = env.attr(id, "brightness").unwrap().as_i64().unwrap();
    assert!((127..=129).contains(&b), "brightness {b}");

    env.call("light", "toggle", id, Value::Null).await;
    wait_for("light off", || env.state(id) == Some(json!("off"))).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reference_integration_round_trip() {
    let env = start().await;
    tokio::spawn(h2_example::run(env.options(h2_example::NAME)));
    let id = "light.example_lamp";
    wait_for("example lamp", || env.state(id) == Some(json!("off"))).await;
    assert_eq!(env.state("sensor.office_temperature"), Some(json!(21)));

    let r = env.call("light", "turn_on", id, json!({"brightness": 200})).await;
    assert!(r[0].ok);
    wait_for("lamp on", || env.attr(id, "brightness") == Some(json!(200))).await;
    assert_eq!(env.state(id), Some(json!("on")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failing_and_offline_integrations_are_contained() {
    let env = start().await;
    let (h2, mut commands) = Integration::connect(env.options("flaky")).await.unwrap();
    h2.announce(Some(Device::new("box", "Flaky Box")), vec![EntityInfo::new("relay", Kind::Switch, "Flaky Relay")]).await.unwrap();
    h2.set_state("relay", json!("off"), None).await.unwrap();
    let id = "switch.flaky_relay";
    wait_for("relay", || env.state(id) == Some(json!("off"))).await;

    // The integration rejects the command: the caller sees the error.
    let worker = tokio::spawn(async move {
        while let Some(cmd) = commands.next().await {
            cmd.fail("relay is welded shut").await;
        }
    });
    let r = env.call("switch", "turn_on", id, Value::Null).await;
    assert!(!r[0].ok);
    assert_eq!(r[0].error.as_deref(), Some("relay is welded shut"));

    // The integration goes away: its entities become unavailable and calls fail fast.
    worker.abort();
    h2.shutdown().await.unwrap();
    wait_for("unavailable", || env.state(id) == Some(json!("unavailable"))).await;
    let t = std::time::Instant::now();
    let r = env.call("switch", "turn_on", id, Value::Null).await;
    assert!(!r[0].ok);
    assert!(t.elapsed() < Duration::from_secs(1), "offline integration should fail fast");

    // Garbage on the protocol topics is rejected without disturbing the core.
    let mut mo = MqttOptions::new("vandal", "127.0.0.1", env.port);
    mo.set_credentials("hydrogen", env.password.clone());
    let (c, mut ev) = AsyncClient::new(mo, 8);
    tokio::spawn(async move { while ev.poll().await.is_ok() {} });
    c.publish("h2/flaky/discovery/x", QoS::AtLeastOnce, false, "{not json").await.unwrap();
    c.publish("h2/BAD NAME/status", QoS::AtLeastOnce, false, "online").await.unwrap();
    c.publish("h2/flaky/state/relay", QoS::AtLeastOnce, false, r#"{"state": "purple"}"#).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(env.state(id), Some(json!("unavailable")));
}

#[tokio::test]
async fn broker_rejects_unknown_credentials() {
    let env = start().await;
    let mut mo = MqttOptions::new("intruder", "127.0.0.1", env.port);
    mo.set_credentials("hydrogen", "wrong");
    let (_c, mut ev) = AsyncClient::new(mo, 8);
    let first = tokio::time::timeout(Duration::from_secs(3), ev.poll()).await.unwrap();
    assert!(!matches!(first, Ok(Event::Incoming(Packet::ConnAck(ref a))) if a.code == rumqttc::ConnectReturnCode::Success));
}
