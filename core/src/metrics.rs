//! Prometheus text-format metrics, hand-rolled to avoid a metrics runtime.

use std::fmt::Write;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use crate::App;

#[derive(Default)]
pub struct Metrics {
    pub http_requests: AtomicU64,
    pub ws_clients: AtomicU64,
    pub ws_messages_out: AtomicU64,
    pub service_calls: AtomicU64,
    pub service_errors: AtomicU64,
    pub mqtt_messages_in: AtomicU64,
    pub mqtt_messages_out: AtomicU64,
    pub automation_runs: AtomicU64,
    pub automation_errors: AtomicU64,
}

/// Resident set size in bytes (Linux only; `None` elsewhere).
pub fn rss_bytes() -> Option<u64> {
    let s = std::fs::read_to_string("/proc/self/statm").ok()?;
    let pages: u64 = s.split_whitespace().nth(1)?.parse().ok()?;
    Some(pages * 4096)
}

pub fn render(app: &App) -> String {
    let m = &app.metrics;
    let mut out = String::with_capacity(2048);
    let mut metric = |name: &str, kind: &str, help: &str, v: f64| {
        let _ = writeln!(out, "# HELP {name} {help}\n# TYPE {name} {kind}\n{name} {v}");
    };
    metric("h2_http_requests_total", "counter", "HTTP requests served", m.http_requests.load(Relaxed) as f64);
    metric("h2_ws_clients", "gauge", "Connected WebSocket clients", m.ws_clients.load(Relaxed) as f64);
    metric("h2_ws_messages_out_total", "counter", "WebSocket messages sent", m.ws_messages_out.load(Relaxed) as f64);
    metric("h2_service_calls_total", "counter", "Service calls", m.service_calls.load(Relaxed) as f64);
    metric("h2_service_errors_total", "counter", "Failed per-entity service calls", m.service_errors.load(Relaxed) as f64);
    metric("h2_mqtt_messages_in_total", "counter", "MQTT messages received by the core", m.mqtt_messages_in.load(Relaxed) as f64);
    metric("h2_mqtt_messages_out_total", "counter", "MQTT messages published by the core", m.mqtt_messages_out.load(Relaxed) as f64);
    metric("h2_automation_runs_total", "counter", "Automation runs", m.automation_runs.load(Relaxed) as f64);
    metric("h2_automation_errors_total", "counter", "Automation runs that failed", m.automation_errors.load(Relaxed) as f64);
    metric("h2_entities", "gauge", "Registered entities", app.registry.entities().len() as f64);
    metric("h2_states", "gauge", "Entities with a state", app.states.len() as f64);
    metric("h2_uptime_seconds", "gauge", "Seconds since start", app.started.elapsed().as_secs_f64());
    if let Some(rss) = rss_bytes() {
        metric("h2_process_resident_memory_bytes", "gauge", "Resident memory", rss as f64);
    }
    out
}
