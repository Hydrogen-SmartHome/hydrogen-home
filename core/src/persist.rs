//! Writes current states and history samples to SQLite in batches.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use serde_json::Value;
use sqlx::Row;
use tokio::sync::broadcast::error::RecvError;

use crate::db::Db;
use crate::model::State;
use crate::state::{Event, StateStore};
use crate::App;

/// Load persisted states into the store (no events).
pub async fn restore(db: &Db, store: &StateStore) -> Result<usize> {
    let rows = sqlx::query("SELECT entity_id, value, attributes, last_changed, last_updated FROM states")
        .fetch_all(db)
        .await?;
    let n = rows.len();
    for r in rows {
        let value: String = r.get(1);
        let attrs: String = r.get(2);
        store.restore(
            r.get(0),
            State {
                value: serde_json::from_str(&value).unwrap_or(Value::Null),
                attributes: serde_json::from_str(&attrs).unwrap_or_default(),
                last_changed: r.get(3),
                last_updated: r.get(4),
            },
        );
    }
    Ok(n)
}

#[derive(Default)]
struct Batch {
    /// Latest state per entity; `None` = removed.
    current: HashMap<String, Option<Arc<State>>>,
    /// (entity_id, ts, value) samples for history.
    history: Vec<(String, i64, Value)>,
}

impl Batch {
    fn is_empty(&self) -> bool {
        self.current.is_empty() && self.history.is_empty()
    }
}

/// History key cache, entity_id -> compact integer id.
pub struct Keys(HashMap<String, i64>, HashMap<i64, i64>);

impl Keys {
    pub fn new() -> Self {
        Self(HashMap::new(), HashMap::new())
    }

    /// History rows are keyed by (eid, ts); bump colliding timestamps so
    /// changes within the same millisecond are all kept.
    pub fn unique_ts(&mut self, eid: i64, ts: i64) -> i64 {
        let last = self.1.entry(eid).or_insert(i64::MIN);
        let ts = ts.max(*last + 1);
        *last = ts;
        ts
    }

    pub async fn get(&mut self, conn: &mut sqlx::SqliteConnection, entity_id: &str) -> Result<i64> {
        if let Some(id) = self.0.get(entity_id) {
            return Ok(*id);
        }
        sqlx::query("INSERT OR IGNORE INTO history_keys (entity_id) VALUES (?)").bind(entity_id).execute(&mut *conn).await?;
        let id: i64 = sqlx::query_scalar("SELECT id FROM history_keys WHERE entity_id = ?")
            .bind(entity_id)
            .fetch_one(&mut *conn)
            .await?;
        self.0.insert(entity_id.to_string(), id);
        Ok(id)
    }
}

impl Default for Keys {
    fn default() -> Self {
        Self::new()
    }
}

pub fn split_value(v: &Value) -> (Option<f64>, Option<String>) {
    match v {
        Value::Number(n) => (n.as_f64(), None),
        Value::String(s) => (None, Some(s.clone())),
        Value::Bool(b) => (None, Some(if *b { "on".into() } else { "off".into() })),
        Value::Null => (None, None),
        other => (None, Some(other.to_string())),
    }
}

async fn flush(db: &Db, keys: &mut Keys, batch: Batch) -> Result<()> {
    let mut tx = db.begin().await?;
    for (id, state) in &batch.current {
        match state {
            Some(s) => {
                sqlx::query(
                    "INSERT INTO states (entity_id, value, attributes, last_changed, last_updated) VALUES (?, ?, ?, ?, ?) \
                     ON CONFLICT(entity_id) DO UPDATE SET value = excluded.value, attributes = excluded.attributes, \
                     last_changed = excluded.last_changed, last_updated = excluded.last_updated",
                )
                .bind(id)
                .bind(s.value.to_string())
                .bind(serde_json::to_string(&s.attributes)?)
                .bind(s.last_changed)
                .bind(s.last_updated)
                .execute(&mut *tx)
                .await?;
            }
            None => {
                sqlx::query("DELETE FROM states WHERE entity_id = ?").bind(id).execute(&mut *tx).await?;
            }
        }
    }
    for (id, ts, value) in &batch.history {
        let eid = keys.get(&mut tx, id).await?;
        let ts = keys.unique_ts(eid, *ts);
        let (num, txt) = split_value(value);
        sqlx::query("INSERT OR REPLACE INTO history_raw (eid, ts, num, txt) VALUES (?, ?, ?, ?)")
            .bind(eid)
            .bind(ts)
            .bind(num)
            .bind(txt)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Background task: collects state changes from the bus and writes them once a second.
pub async fn run(app: Arc<App>) {
    let mut rx = app.bus.subscribe();
    let mut keys = Keys::new();
    let mut batch = Batch::default();
    let mut tick = tokio::time::interval(Duration::from_millis(app.config.persist_interval_ms));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            ev = rx.recv() => match ev {
                Ok(Event::State(c)) => {
                    if let Some(new) = &c.new {
                        if c.value_changed() {
                            batch.history.push((c.entity_id.clone(), new.last_changed, new.value.clone()));
                        }
                    }
                    batch.current.insert(c.entity_id.clone(), c.new.clone());
                }
                Ok(_) => {}
                Err(RecvError::Lagged(n)) => {
                    // Missed some changes: write a full snapshot of current state.
                    tracing::warn!(missed = n, "persistence lagged; writing full snapshot");
                    for (id, s) in app.states.all() {
                        batch.current.insert(id, Some(s));
                    }
                }
                Err(RecvError::Closed) => break,
            },
            _ = tick.tick() => {
                if !batch.is_empty() {
                    let b = std::mem::take(&mut batch);
                    if let Err(e) = flush(&app.db, &mut keys, b).await {
                        tracing::error!(error = %e, "failed to persist states");
                    }
                }
            }
            _ = app.shutdown.cancelled() => break,
        }
    }
    if !batch.is_empty() {
        if let Err(e) = flush(&app.db, &mut keys, batch).await {
            tracing::error!(error = %e, "failed to persist states on shutdown");
        }
    }
}
