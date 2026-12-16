//! Runs bundled integrations as child processes and restarts them when they exit.
//! A crashing integration only ever takes down its own process.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::process::Command;

use crate::mqtt::Endpoint;
use crate::App;

pub fn spawn_all(app: &Arc<App>, ep: &Endpoint) {
    for name in app.config.integrations.clone() {
        tokio::spawn(supervise(app.clone(), name, ep.clone()));
    }
}

async fn supervise(app: Arc<App>, name: String, ep: Endpoint) {
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(e) => {
            tracing::error!(error = %e, "cannot locate own executable; integrations disabled");
            return;
        }
    };
    let mut backoff = Duration::from_secs(1);
    loop {
        let mut cmd = Command::new(&exe);
        cmd.arg("integration")
            .arg(&name)
            .env("H2_MQTT_HOST", &ep.host)
            .env("H2_MQTT_PORT", ep.port.to_string())
            .env("H2_DATA", &app.config.data_dir)
            .kill_on_drop(true);
        if let (Some(u), Some(p)) = (&ep.username, &ep.password) {
            cmd.env("H2_MQTT_USER", u).env("H2_MQTT_PASSWORD", p);
        }
        let started = Instant::now();
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                tracing::error!(integration = %name, error = %e, "failed to start integration");
                tokio::time::sleep(backoff).await;
                continue;
            }
        };
        tracing::info!(integration = %name, pid = child.id(), "integration started");
        tokio::select! {
            status = child.wait() => {
                tracing::warn!(integration = %name, ?status, "integration exited; restarting in {:?}", backoff);
            }
            _ = app.shutdown.cancelled() => {
                let _ = child.kill().await;
                return;
            }
        }
        // A process that ran for a while gets a fresh backoff.
        if started.elapsed() > Duration::from_secs(60) {
            backoff = Duration::from_secs(1);
        }
        tokio::select! {
            _ = tokio::time::sleep(backoff) => {}
            _ = app.shutdown.cancelled() => return,
        }
        backoff = (backoff * 2).min(Duration::from_secs(60));
    }
}
