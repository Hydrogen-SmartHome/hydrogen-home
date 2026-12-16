//! Reference integration: one virtual lamp and one temperature sensor.
//! Read this first when writing an integration; it uses the whole SDK surface.

use std::time::Duration;

use anyhow::Result;
use hydrogen_sdk::{attrs, Device, EntityInfo, Integration, Kind, Options};
use serde_json::json;

pub const NAME: &str = "example";

pub async fn run(opts: Options) -> Result<()> {
    let (h2, mut commands) = Integration::connect(opts).await?;

    h2.announce(
        Some(Device::new("example-lamp", "Example Lamp").manufacturer("Hydrogen").model("Virtual lamp").area("Office")),
        vec![EntityInfo::new("lamp", Kind::Light, "Example Lamp").capabilities(json!({"brightness": true}))],
    )
    .await?;
    h2.announce(
        Some(Device::new("example-thermo", "Example Thermometer").manufacturer("Hydrogen").area("Office")),
        vec![EntityInfo::new("temp", Kind::Sensor, "Office Temperature").device_class("temperature").unit("°C")],
    )
    .await?;

        let mut brightness = 128;
    let mut temp = 21.0_f64;
    h2.set_state("lamp", json!("off"), attrs(json!({"brightness": brightness}))).await?;
    h2.set_state("temp", json!(temp), None).await?;

    let mut tick = tokio::time::interval(Duration::from_secs(60));
    tick.tick().await; // the first tick fires immediately
    loop {
        tokio::select! {
            cmd = commands.next() => {
                let Some(cmd) = cmd else { break };
                if cmd.unique_id != "lamp" {
                    cmd.fail("this entity takes no commands").await;
                    continue;
                }
                let on = match cmd.service.as_str() {
                    "turn_on" => {
                        if let Some(b) = cmd.data_f64("brightness") {
                            brightness = b as i64;
                        }
                        true
                    }
                    "turn_off" => false,
                    _ => {
                        let msg = format!("unsupported service {}", cmd.service);
                        cmd.fail(msg).await;
                        continue;
                    }
                };
                h2.set_state("lamp", json!(if on { "on" } else { "off" }), attrs(json!({"brightness": brightness}))).await?;
                cmd.ok().await;
            }
            _ = tick.tick() => {
                temp = ((temp + 0.1) * 10.0).round() / 10.0;
                if temp > 23.0 { temp = 20.0; }
                h2.set_state("temp", json!(temp), None).await?;
            }
            _ = tokio::signal::ctrl_c() => break,
        }
    }
    h2.shutdown().await
}
