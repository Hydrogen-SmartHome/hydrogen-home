//! Hydrogen core: entity model, state engine, persistence and API.

pub mod api;
pub mod auth;
pub mod config;
pub mod db;
pub mod demo;
pub mod history;
pub mod integration;
pub mod metrics;
pub mod model;
pub mod persist;
pub mod registry;
pub mod services;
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
    pub config: Config,
    pub db: db::Db,
    pub bus: state::Bus,
    pub states: state::StateStore,
    pub registry: registry::Registry,
    pub hub: services::Hub,
    pub auth: auth::Auth,
    pub login_limiter: auth::LoginLimiter,
    pub metrics: metrics::Metrics,
    pub shutdown: Shutdown,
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
        tracing::debug!(restored, entities = registry.entities().len(), "state restored");
        Ok(Arc::new(App {
            config,
            db,
            bus,
            states,
            registry,
            hub: services::Hub::default(),
            auth,
            login_limiter: auth::LoginLimiter::new(10, 5 * 60_000),
            metrics: metrics::Metrics::default(),
            shutdown: Shutdown::new(),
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
        Ok(())
    }
}
