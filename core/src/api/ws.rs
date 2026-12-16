//! WebSocket: pushes a snapshot, then coalesced state diffs; accepts service calls.
//!
//! Server -> client:
//!   {"t":"hello","version":"..."}
//!   {"t":"snapshot","states":{id: full}}
//!   {"t":"s","d":{id: diff | null}}          coalesced every 50 ms
//!   {"t":"reg","kind":"entity","id":"...","removed":false}
//!   {"t":"event","entity_id":"...","event":"...","data":{}}
//!   {"t":"integration","name":"...","online":true}
//!   {"t":"notify","title":"...","message":"..."}
//!   {"t":"result","id":1,"ok":true,"results":[...]} | {"t":"result","id":1,"ok":false,"error":"..."}
//!   {"t":"pong","id":1}
//! Client -> server:
//!   {"t":"call","id":1,"domain":"light","service":"turn_on","target":{"entity_id":"light.x"},"data":{}}
//!   {"t":"ping","id":1}

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::Response;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;

use super::{AppState, CurrentUser};
use crate::model::State as EntityState;
use crate::services::{self, Target};
use crate::state::{diff, Event};

const FLUSH: Duration = Duration::from_millis(50);

pub async fn upgrade(State(app): State<AppState>, _u: CurrentUser, ws: WebSocketUpgrade) -> Response {
    ws.max_message_size(64 * 1024).on_upgrade(move |socket| session(app, socket))
}

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum ClientMsg {
    Call {
        id: u64,
        domain: String,
        service: String,
        #[serde(default)]
        target: Target,
        #[serde(default)]
        data: Value,
    },
    Ping {
        #[serde(default)]
        id: u64,
    },
}

struct ClientGuard(AppState);
impl Drop for ClientGuard {
    fn drop(&mut self) {
        self.0.metrics.ws_clients.fetch_sub(1, Ordering::Relaxed);
    }
}

fn snapshot(app: &AppState) -> (HashMap<String, Arc<EntityState>>, String) {
    let all = app.states.all();
    let mut states = Map::new();
    for (id, s) in &all {
        states.insert(id.clone(), diff(None, s));
    }
    (all.into_iter().collect(), json!({"t": "snapshot", "states": states}).to_string())
}

async fn session(app: AppState, socket: WebSocket) {
    app.metrics.ws_clients.fetch_add(1, Ordering::Relaxed);
    let _guard = ClientGuard(app.clone());
    let (mut tx, mut rx) = socket.split();
    // Subscribe before taking the snapshot so nothing falls in between.
    let mut bus = app.bus.subscribe();
    let (mut sent, snap) = snapshot(&app);
    let hello = json!({"t": "hello", "version": env!("CARGO_PKG_VERSION")}).to_string();
    if tx.send(Message::Text(hello.into())).await.is_err() || tx.send(Message::Text(snap.into())).await.is_err() {
        return;
    }

    let (out_tx, mut out_rx) = mpsc::channel::<String>(32);
    let mut pending: HashMap<String, Option<Arc<EntityState>>> = HashMap::new();
    let flush = tokio::time::sleep(FLUSH);
    tokio::pin!(flush);
    let mut armed = false;
    let mut keepalive = tokio::time::interval(Duration::from_secs(30));
    keepalive.tick().await;

    loop {
        let mut outgoing: Option<String> = None;
        tokio::select! {
            msg = rx.next() => match msg {
                Some(Ok(Message::Text(t))) => {
                    match serde_json::from_str::<ClientMsg>(&t) {
                        Ok(ClientMsg::Ping { id }) => outgoing = Some(json!({"t": "pong", "id": id}).to_string()),
                        Ok(ClientMsg::Call { id, domain, service, target, data }) => {
                            let (app, out) = (app.clone(), out_tx.clone());
                            tokio::spawn(async move {
                                let reply = match services::call(&app, &domain, &service, &target, data).await {
                                    Ok(results) => {
                                        let ok = results.iter().all(|r| r.ok);
                                        json!({"t": "result", "id": id, "ok": ok, "results": results})
                                    }
                                    Err(e) => json!({"t": "result", "id": id, "ok": false, "error": e.to_string()}),
                                };
                                let _ = out.send(reply.to_string()).await;
                            });
                        }
                        Err(e) => outgoing = Some(json!({"t": "error", "error": e.to_string()}).to_string()),
                    }
                }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                Some(Ok(_)) => {}
            },
            ev = bus.recv() => match ev {
                Ok(Event::State(c)) => {
                    pending.insert(c.entity_id.clone(), c.new.clone());
                    if !armed {
                        flush.as_mut().reset(tokio::time::Instant::now() + FLUSH);
                        armed = true;
                    }
                }
                Ok(Event::Registry { kind, id, removed }) => {
                    outgoing = Some(json!({"t": "reg", "kind": kind, "id": id, "removed": removed}).to_string());
                }
                Ok(Event::Device { entity_id, event, data }) => {
                    outgoing = Some(json!({"t": "event", "entity_id": entity_id, "event": event, "data": data}).to_string());
                }
                Ok(Event::Notification { title, message }) => {
                    outgoing = Some(json!({"t": "notify", "title": title, "message": message}).to_string());
                }
                Ok(Event::Integration { name, online }) => {
                    outgoing = Some(json!({"t": "integration", "name": name, "online": online}).to_string());
                }
                Err(RecvError::Lagged(_)) => {
                    // Too slow to keep up: start over from a fresh snapshot.
                    pending.clear();
                    let (s, snap) = snapshot(&app);
                    sent = s;
                    outgoing = Some(snap);
                }
                Err(RecvError::Closed) => break,
            },
            _ = &mut flush, if armed => {
                armed = false;
                let mut d = Map::new();
                for (id, new) in pending.drain() {
                    match new {
                        Some(n) => {
                            if sent.get(&id).is_some_and(|o| Arc::ptr_eq(o, &n)) {
                                continue;
                            }
                            d.insert(id.clone(), diff(sent.get(&id).map(|s| s.as_ref()), &n));
                            sent.insert(id, n);
                        }
                        None => {
                            if sent.remove(&id).is_some() {
                                d.insert(id, Value::Null);
                            }
                        }
                    }
                }
                if !d.is_empty() {
                    outgoing = Some(json!({"t": "s", "d": d}).to_string());
                }
            }
            Some(m) = out_rx.recv() => outgoing = Some(m),
            _ = keepalive.tick() => {
                if tx.send(Message::Ping(Default::default())).await.is_err() {
                    break;
                }
            }
            _ = app.shutdown.cancelled() => break,
        }
        if let Some(m) = outgoing {
            app.metrics.ws_messages_out.fetch_add(1, Ordering::Relaxed);
            if tx.send(Message::Text(m.into())).await.is_err() {
                break;
            }
        }
    }
    let _ = tx.close().await;
}
