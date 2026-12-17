//! Hydrogen core: entity model, state engine, persistence and API.

pub mod addons;
pub mod household;
pub mod api;
pub mod auth;
pub mod automation;
pub mod backup;
pub mod config;
pub mod dashboards;
pub mod db;
pub mod demo;
pub mod energy;
pub mod history;
pub mod integration;
pub mod metrics;
pub mod model;
pub mod mqtt;
pub mod persist;
pub mod presence;
pub mod registry;
pub mod scenes;
pub mod services;
pub mod sigenergy;
pub mod sun;
pub mod supervisor;
pub mod state;
pub mod util;
pub mod web;

use std::sync::Arc;
use std::time::Instant;

use anyhow::Result;
use tokio::sync::watch;

pub use config::Config;

/// Cooperative shutdown signal shared by background tasks.
pub struct Shutdown(watch::Sender<bool>);

impl Shutdown {
    pub fn new() -> Self {
        Self(watch::channel(false).0)
    }
    pub fn trigger(&self) {
        self.0.send_replace(true);
    }
    pub fn is_triggered(&self) -> bool {
        *self.0.borrow()
    }
    pub async fn cancelled(&self) {
        let mut rx = self.0.subscribe();
        while !*rx.borrow_and_update() {
            if rx.changed().await.is_err() {
                return;
            }
        }
    }
}

impl Default for Shutdown {
    fn default() -> Self {
        Self::new()
    }
}

pub struct App {
    pub sigenergy: sigenergy::Plant,
    pub addon_endpoint: std::sync::OnceLock<Option<mqtt::Endpoint>>,
    pub addons: std::sync::RwLock<addons::Registry>,
    pub helper_write: tokio::sync::Mutex<()>,
    pub config: Config,
    pub db: db::Db,
    pub bus: state::Bus,
    pub states: state::StateStore,
    pub registry: registry::Registry,
    pub scenes: scenes::Scenes,
    pub presence: presence::Presence,
    pub automations: Arc<automation::Engine>,
    pub hub: services::Hub,
    pub auth: auth::Auth,
    pub login_limiter: auth::LoginLimiter,
    pub metrics: metrics::Metrics,
    pub shutdown: Shutdown,
    /// Set when the process should re-execute itself after shutting down (restore).
    pub restart: std::sync::atomic::AtomicBool,
    pub started: Instant,
}

impl App {
    /// Build the application state on an opened database and restore persisted state.
    pub async fn new(config: Config, db: db::Db) -> Result<Arc<App>> {
        let bus = state::Bus::new(1024);
        let states = state::StateStore::new(bus.clone());
        let restored = persist::restore(&db, &states).await?;
        let registry = registry::Registry::load(db.clone(), bus.clone()).await?;
        let auth = auth::Auth::new(db.clone()).await?;
        let scenes = scenes::Scenes::load(db.clone()).await?;
        let presence = presence::Presence::load(&db).await?;
        tracing::debug!(restored, entities = registry.entities().len(), "state restored");
        Ok(Arc::new(App {
            sigenergy: sigenergy::Plant::load(&db).await?,
            addon_endpoint: Default::default(),
            helper_write: Default::default(),
            addons: std::sync::RwLock::new(addons::discover(&config, &db).await?),
            config,
            db,
            bus,
            states,
            registry,
            scenes,
            presence,
            automations: Arc::new(automation::Engine::new()),
            hub: services::Hub::default(),
            auth,
            login_limiter: auth::LoginLimiter::new(10, 5 * 60_000),
            metrics: metrics::Metrics::default(),
            shutdown: Shutdown::new(),
            restart: std::sync::atomic::AtomicBool::new(false),
            started: Instant::now(),
        }))
    }

    /// Start background tasks: persistence, history maintenance, built-in integrations.
    pub async fn start(self: &Arc<Self>) -> Result<()> {
        tokio::spawn(persist::run(self.clone()));
        tokio::spawn(history::run(self.clone()));
        if self.config.demo {
            demo::setup(self).await?;
        }
        let n = self.automations.load(self).await?;
        let endpoint = self.mqtt_endpoint()?;
        addons::start(self, endpoint.clone());
        self.automations.start(self);
        tokio::spawn(sigenergy::run(self.clone()));
        household::start(self.clone());
        tokio::spawn(presence::run(self.clone()));
        tracing::debug!(automations = n, "automation engine started");
        if let Some(ep) = endpoint {
            tokio::spawn(mqtt::run_bridge(self.clone(), ep.clone()));
            supervisor::spawn_all(self, &ep);
        } else if !self.config.integrations.is_empty() {
            tracing::warn!("MQTT is disabled; bundled integrations will not run");
        }
        Ok(())
    }

    /// Start the embedded broker if configured and return how to reach the broker.
    fn mqtt_endpoint(&self) -> Result<Option<mqtt::Endpoint>> {
        use config::MqttMode;
        Ok(match &self.config.mqtt {
            MqttMode::Disabled => None,
            MqttMode::External { host, port, username, password } => Some(mqtt::Endpoint {
                host: host.clone(),
                port: *port,
                username: username.clone(),
                password: password.clone(),
            }),
            MqttMode::Embedded { bind } => {
                let users = mqtt::load_users(&self.config.data_dir)?;
                let core_pw = users.get(mqtt::CORE_USER).cloned();
                let auth = if self.config.mqtt_anonymous { None } else { Some(users) };
                mqtt::start_broker(*bind, auth)?;
                let host = if bind.ip().is_unspecified() { "127.0.0.1".to_string() } else { bind.ip().to_string() };
                tracing::info!(addr = %bind, anonymous = self.config.mqtt_anonymous, "embedded MQTT broker listening");
                Some(mqtt::Endpoint { host, port: bind.port(), username: Some(mqtt::CORE_USER.into()), password: core_pw })
            }
        })
    }
}
