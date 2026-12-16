//! Command-line / environment configuration.

use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::{anyhow, bail, Result};

use crate::history::Retention;

#[derive(Debug, Clone)]
pub enum MqttMode {
    /// Run the embedded broker on this address.
    Embedded { bind: SocketAddr },
    /// Connect to an external broker, e.g. Mosquitto.
    External { host: String, port: u16, username: Option<String>, password: Option<String> },
    Disabled,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub data_dir: PathBuf,
    pub bind: SocketAddr,
    pub mqtt: MqttMode,
    /// Let clients connect to the embedded broker without credentials.
    pub mqtt_anonymous: bool,
    pub demo: bool,
    pub log_json: bool,
    /// Serve the UI from this directory instead of the embedded copy (development).
    pub web_dir: Option<PathBuf>,
    /// Integrations to run as supervised child processes, e.g. "mqtt-discovery".
    pub integrations: Vec<String>,
    pub persist_interval_ms: u64,
    pub command_timeout_ms: u64,
    pub retention: Retention,
    pub worker_threads: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            data_dir: PathBuf::from("data"),
            bind: "0.0.0.0:8123".parse().unwrap(),
            mqtt: MqttMode::Embedded { bind: "0.0.0.0:1883".parse().unwrap() },
            mqtt_anonymous: false,
            demo: false,
            log_json: false,
            web_dir: None,
            integrations: Vec::new(),
            persist_interval_ms: 1000,
            command_timeout_ms: 5000,
            retention: Retention::default(),
            worker_threads: 2,
        }
    }
}

pub const USAGE: &str = "\
hydrogen - lightweight local smart home

USAGE: hydrogen [OPTIONS]
       hydrogen integration <name>    (run a bundled integration; normally started for you)
       hydrogen healthcheck           (exit 0 if the local server is healthy)

OPTIONS:
  --data <dir>             data directory (default ./data)            [H2_DATA]
  --bind <addr>            HTTP listen address (default 0.0.0.0:8123) [H2_BIND]
  --mqtt-bind <addr>       embedded broker address (default 0.0.0.0:1883)
  --mqtt-url <host:port>   use an external broker instead            [H2_MQTT_URL]
  --mqtt-user <name>       external broker username                   [H2_MQTT_USER]
  --mqtt-password <pw>     external broker password                   [H2_MQTT_PASSWORD]
  --mqtt-anonymous         allow broker clients without credentials
                           (users otherwise come from <data>/mqtt_users.json)
  --no-mqtt                disable MQTT entirely
  --integration <name>     run a bundled integration (repeatable)     [H2_INTEGRATIONS, comma separated]
  --demo                   add a virtual demo home
  --web-dir <dir>          serve UI files from disk (development)
  --log-json               JSON logs
  --threads <n>            runtime worker threads (default 2)
  -h, --help               show this help
  -V, --version            show version
";

impl Config {
    pub fn from_args(args: impl IntoIterator<Item = String>) -> Result<Self> {
        let mut c = Config::default();
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        if let Some(v) = env("H2_DATA") {
            c.data_dir = v.into();
        }
        if let Some(v) = env("H2_BIND") {
            c.bind = v.parse()?;
        }
        let (mut mqtt_url, mut mqtt_user, mut mqtt_pw) = (env("H2_MQTT_URL"), env("H2_MQTT_USER"), env("H2_MQTT_PASSWORD"));
        if let Some(v) = env("H2_INTEGRATIONS") {
            c.integrations = v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
        }
        let mut mqtt_bind: Option<SocketAddr> = None;
        let mut no_mqtt = false;

        let mut it = args.into_iter();
        while let Some(a) = it.next() {
            let mut val = || it.next().ok_or_else(|| anyhow!("{a} needs a value"));
            match a.as_str() {
                "--data" => c.data_dir = val()?.into(),
                "--bind" => c.bind = val()?.parse()?,
                "--mqtt-bind" => mqtt_bind = Some(val()?.parse()?),
                "--mqtt-url" => mqtt_url = Some(val()?),
                "--mqtt-user" => mqtt_user = Some(val()?),
                "--mqtt-password" => mqtt_pw = Some(val()?),
                "--no-mqtt" => no_mqtt = true,
                "--mqtt-anonymous" => c.mqtt_anonymous = true,
                "--integration" => c.integrations.push(val()?),
                "--demo" => c.demo = true,
                "--web-dir" => c.web_dir = Some(val()?.into()),
                "--log-json" => c.log_json = true,
                "--threads" => c.worker_threads = val()?.parse::<usize>()?.clamp(1, 16),
                other => bail!("unknown option {other}\n\n{USAGE}"),
            }
        }

        c.mqtt = if no_mqtt {
            MqttMode::Disabled
        } else if let Some(url) = mqtt_url {
            let url = url.trim_start_matches("mqtt://");
            let (host, port) = match url.rsplit_once(':') {
                Some((h, p)) => (h.to_string(), p.parse()?),
                None => (url.to_string(), 1883),
            };
            MqttMode::External { host, port, username: mqtt_user, password: mqtt_pw }
        } else {
            MqttMode::Embedded { bind: mqtt_bind.unwrap_or("0.0.0.0:1883".parse().unwrap()) }
        };
        Ok(c)
    }

    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join("hydrogen.db")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(a: &[&str]) -> Result<Config> {
        Config::from_args(a.iter().map(|s| s.to_string()))
    }

    #[test]
    fn parses_flags() {
        let c = parse(&["--data", "/tmp/x", "--demo", "--mqtt-url", "mqtt://broker:1884", "--integration", "mqtt-discovery"]).unwrap();
        assert_eq!(c.data_dir, PathBuf::from("/tmp/x"));
        assert!(c.demo);
        assert!(matches!(c.mqtt, MqttMode::External { ref host, port: 1884, .. } if host == "broker"));
        assert_eq!(c.integrations, vec!["mqtt-discovery"]);
        assert!(parse(&["--bogus"]).is_err());
        assert!(parse(&["--bind"]).is_err());
        assert!(matches!(parse(&["--no-mqtt"]).unwrap().mqtt, MqttMode::Disabled));
    }
}
