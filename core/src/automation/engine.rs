//! Runs automations: matches triggers against the event bus and the clock, checks
//! conditions, and executes actions according to the automation's mode.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use anyhow::{bail, Result};
use chrono::{DateTime, Local, NaiveTime, TimeZone, Utc};
use serde::Serialize;
use serde_json::{json, Value};
use sqlx::Row;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::Notify;
use tokio::task::AbortHandle;

use super::conditions::{self, same, subject, Ctx};
use super::lua;
use super::model::{parse_hhmm, Action, Automation, Condition, Mode, Trigger};
use crate::model::{EntityKind, State};
use crate::services::{self, Target};
use crate::state::{Event, RegistryKind, StateChange};
use crate::util::{now_ms, slugify};
use crate::App;

#[derive(Debug, Clone, Serialize)]
pub struct Step {
    pub index: usize,
    pub action: String,
    pub at: i64,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Trace {
    pub id: u64,
    pub started: i64,
    pub finished: Option<i64>,
    pub trigger: Value,
    /// running | ok | error | stopped | cancelled | skipped
    pub outcome: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Notification {
    pub at: i64,
    pub title: Option<String>,
    pub message: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub id: String,
    pub config: Value,
    pub last_triggered: Option<i64>,
    pub running: usize,
}

struct Def {
    auto: Automation,
    raw: Value,
}

#[derive(Default)]
struct Runner {
    queue: Arc<tokio::sync::Mutex<()>>,
    current: Option<(AbortHandle, Arc<Mutex<Trace>>)>,
    running: Arc<AtomicUsize>,
}

pub struct Engine {
    defs: RwLock<HashMap<String, Arc<Def>>>,
    runners: Mutex<HashMap<String, Runner>>,
    traces: Mutex<HashMap<String, VecDeque<Arc<Mutex<Trace>>>>>,
    last: Mutex<HashMap<String, i64>>,
    /// Pending "state held for N seconds" timers, by (automation, trigger index).
    holds: Mutex<HashMap<(String, usize), AbortHandle>>,
    notifications: Mutex<VecDeque<Notification>>,
    reschedule: Notify,
    next_trace: AtomicU64,
}

const MAX_TRACES: usize = 10;
const MAX_NOTIFICATIONS: usize = 50;

struct RunningGuard(Arc<AtomicUsize>);
impl Drop for RunningGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

fn action_name(a: &Action) -> String {
    match a {
        Action::Call { domain, service, .. } => format!("{domain}.{service}"),
        Action::Delay { seconds } => format!("delay {seconds}s"),
        Action::Wait { entity_id, .. } => format!("wait for {entity_id}"),
        Action::Shopping { .. } => "shopping".into(),
        Action::Notify { .. } => "notify".into(),
        Action::Scene { scene_id } => format!("scene {scene_id}"),
        Action::Condition { .. } => "condition".into(),
        Action::Lua { .. } => "lua".into(),
    }
}

/// Does a state change satisfy a state trigger (ignoring `for_s`)?
pub fn state_trigger_matches(t: &Trigger, c: &StateChange) -> bool {
    let Trigger::State { entity_id, to, from, above, below, attribute, .. } = t else { return false };
    if &c.entity_id != entity_id {
        return false;
    }
    let Some(new) = c.new.as_deref().map(|s| subject(s, attribute)) else { return false };
    let old = c.old.as_deref().map(|s| subject(s, attribute));
    if old.as_ref() == Some(&new) {
        return false;
    }
    // Devices dropping off and coming back shouldn't fire "any change" triggers.
    let flaky = |v: &Value| v == "unavailable" || v == "unknown";
    if to.is_none() && from.is_none() && (flaky(&new) || old.as_ref().is_some_and(flaky)) {
        return false;
    }
    if let Some(to) = to {
        if !same(&new, to) {
            return false;
        }
    }
    if let Some(from) = from {
        if !old.as_ref().is_some_and(|o| same(o, from)) {
            return false;
        }
    }
    if above.is_some() || below.is_some() {
        let inside = |v: &Value| conditions::as_f64(v).is_some_and(|n| above.is_none_or(|a| n > a) && below.is_none_or(|b| n < b));
        // Fire when the value crosses into the range, not on every change inside it.
        return inside(&new) && !old.as_ref().is_some_and(inside);
    }
    true
}

/// Whether the current value still satisfies a state trigger's target (for `for_s`).
fn still_holds(t: &Trigger, s: Option<&State>) -> bool {
    let Trigger::State { to, above, below, attribute, .. } = t else { return false };
    let Some(v) = s.map(|s| subject(s, attribute)) else { return false };
    to.as_ref().is_none_or(|to| same(&v, to))
        && (above.is_none() && below.is_none()
            || conditions::as_f64(&v).is_some_and(|n| above.is_none_or(|a| n > a) && below.is_none_or(|b| n < b)))
}

/// Next time a clock-based trigger fires after `after`.
pub fn next_fire(t: &Trigger, after: DateTime<Local>, location: Option<(f64, f64)>) -> Option<DateTime<Local>> {
    match t {
        Trigger::Time { at, weekdays } => {
            let secs = parse_hhmm(at)?;
            let time = NaiveTime::from_num_seconds_from_midnight_opt(secs, 0)?;
            for d in 0..9 {
                let date = after.date_naive() + chrono::Duration::days(d);
                let Some(dt) = Local.from_local_datetime(&date.and_time(time)).earliest() else { continue };
                if dt > after && (weekdays.is_empty() || weekdays.iter().any(|w| w.matches(chrono::Datelike::weekday(&dt)))) {
                    return Some(dt);
                }
            }
            None
        }
        Trigger::Cron { expr } => expr.parse::<cron::Schedule>().ok()?.after(&after).next(),
        Trigger::Sun { event, offset_min } => {
            let (lat, lon) = location?;
            crate::sun::next_event(*event, *offset_min, lat, lon, after.with_timezone(&Utc)).map(|t| t.with_timezone(&Local))
        }
        _ => None,
    }
}

impl Engine {
    pub fn new() -> Self {
        Self {
            defs: RwLock::new(HashMap::new()),
            runners: Mutex::new(HashMap::new()),
            traces: Mutex::new(HashMap::new()),
            last: Mutex::new(HashMap::new()),
            holds: Mutex::new(HashMap::new()),
            notifications: Mutex::new(VecDeque::new()),
            reschedule: Notify::new(),
            next_trace: AtomicU64::new(1),
        }
    }

    pub async fn load(&self, app: &App) -> Result<usize> {
        let rows = sqlx::query("SELECT id, config, last_triggered FROM automations").fetch_all(&app.db).await?;
        let mut defs = HashMap::new();
        let mut last = HashMap::new();
        for r in rows {
            let id: String = r.get(0);
            let raw: Value = serde_json::from_str(&r.get::<String, _>(1)).unwrap_or(Value::Null);
            match Automation::parse(&raw) {
                Ok(mut auto) => {
                    auto.id = id.clone();
                    if let Some(t) = r.get::<Option<i64>, _>(2) {
                        last.insert(id.clone(), t);
                    }
                    defs.insert(id, Arc::new(Def { auto, raw }));
                }
                Err(e) => tracing::warn!(automation = id, error = e, "skipping invalid automation"),
            }
        }
        let n = defs.len();
        *self.defs.write().unwrap() = defs;
        *self.last.lock().unwrap() = last;
        self.reschedule.notify_one();
        Ok(n)
    }

    pub fn list(&self) -> Vec<Summary> {
        let defs = self.defs.read().unwrap();
        let last = self.last.lock().unwrap();
        let runners = self.runners.lock().unwrap();
        let mut v: Vec<Summary> = defs
            .iter()
            .map(|(id, d)| Summary {
                id: id.clone(),
                config: d.raw.clone(),
                last_triggered: last.get(id).copied(),
                running: runners.get(id).map(|r| r.running.load(Ordering::Relaxed)).unwrap_or(0),
            })
            .collect();
        v.sort_by(|a, b| a.config["name"].as_str().cmp(&b.config["name"].as_str()));
        v
    }

    pub fn get(&self, id: &str) -> Option<Summary> {
        self.list().into_iter().find(|s| s.id == id)
    }

    pub fn traces(&self, id: &str) -> Vec<Trace> {
        self.traces.lock().unwrap().get(id).map(|q| q.iter().rev().map(|t| t.lock().unwrap().clone()).collect()).unwrap_or_default()
    }

    pub fn notifications(&self) -> Vec<Notification> {
        self.notifications.lock().unwrap().iter().rev().cloned().collect()
    }

    /// Create (`id` = None) or replace an automation. The JSON is stored as given.
    pub async fn save(&self, app: &App, id: Option<&str>, mut raw: Value) -> Result<String> {
        let auto = Automation::parse(&raw).map_err(anyhow::Error::msg)?;
        let id = match id {
            Some(id) => {
                if !self.defs.read().unwrap().contains_key(id) {
                    bail!("no such automation");
                }
                id.to_string()
            }
            None => {
                let defs = self.defs.read().unwrap();
                let base = if auto.id.is_empty() { slugify(&auto.name) } else { slugify(&auto.id) };
                if defs.contains_key(&base) { (2..).map(|n| format!("{base}_{n}")).find(|c| !defs.contains_key(c)).unwrap() } else { base }
            }
        };
        if let Value::Object(m) = &mut raw {
            m.insert("id".into(), Value::String(id.clone()));
        }
        let now = now_ms();
        sqlx::query(
            "INSERT INTO automations (id, config, created_at, updated_at) VALUES (?, ?, ?, ?) \
             ON CONFLICT(id) DO UPDATE SET config = excluded.config, updated_at = excluded.updated_at",
        )
        .bind(&id)
        .bind(serde_json::to_string(&raw)?)
        .bind(now)
        .bind(now)
        .execute(&app.db)
        .await?;
        let mut auto = auto;
        auto.id = id.clone();
        self.cancel_holds(&id);
        self.defs.write().unwrap().insert(id.clone(), Arc::new(Def { auto, raw }));
        self.reschedule.notify_one();
        app.bus.send(Event::Registry { kind: RegistryKind::Automation, id: id.clone(), removed: false });
        Ok(id)
    }

    pub async fn delete(&self, app: &App, id: &str) -> Result<bool> {
        let n = sqlx::query("DELETE FROM automations WHERE id = ?").bind(id).execute(&app.db).await?.rows_affected();
        self.defs.write().unwrap().remove(id);
        self.cancel_holds(id);
        if let Some(r) = self.runners.lock().unwrap().remove(id) {
            if let Some((h, _)) = r.current {
                h.abort();
            }
        }
        self.traces.lock().unwrap().remove(id);
        self.reschedule.notify_one();
        if n > 0 {
            app.bus.send(Event::Registry { kind: RegistryKind::Automation, id: id.to_string(), removed: true });
        }
        Ok(n > 0)
    }

    fn cancel_holds(&self, id: &str) {
        self.holds.lock().unwrap().retain(|(aid, _), h| {
            if aid == id {
                h.abort();
                false
            } else {
                true
            }
        });
    }

    fn enabled(&self) -> Vec<Arc<Def>> {
        self.defs.read().unwrap().values().filter(|d| d.auto.enabled).cloned().collect()
    }

    /// Fire webhook triggers. Returns how many automations ran.
    pub fn webhook(self: &Arc<Self>, app: &Arc<App>, hook: &str, body: Value) -> usize {
        let mut n = 0;
        for d in self.enabled() {
            if d.auto.triggers.iter().any(|t| matches!(t, Trigger::Webhook { id } if id == hook)) {
                self.fire(app, &d.auto.id, json!({"type": "webhook", "id": hook, "data": body}), false);
                n += 1;
            }
        }
        n
    }

    pub async fn location(app: &App) -> Option<(f64, f64)> {
        let loc: Option<Value> = crate::db::kv_get_json(&app.db, "config.location").await.ok().flatten();
        loc.and_then(|l| Some((l["latitude"].as_f64()?, l["longitude"].as_f64()?)))
    }

    fn presence_sensors(app: &App) -> Vec<String> {
        // With people set up, the household sensor is the answer.
        if let Some(id) = crate::presence::Presence::household_sensor(app) {
            return vec![id];
        }
        app.registry
            .entities()
            .into_iter()
            .filter(|e| e.kind == EntityKind::BinarySensor && matches!(e.device_class.as_deref(), Some("presence" | "occupancy")))
            .map(|e| e.id)
            .collect()
    }

    fn check(app: &App, cs: &[Condition], location: Option<(f64, f64)>) -> bool {
        if cs.is_empty() {
            return true;
        }
        let lookup = |id: &str| app.states.get(id);
        let ctx = Ctx { state: &lookup, now: Local::now(), location, presence_sensors: Self::presence_sensors(app) };
        conditions::check_all(cs, &ctx)
    }

    /// Run an automation now (conditions are checked unless `skip_conditions`).
    pub fn fire(self: &Arc<Self>, app: &Arc<App>, id: &str, trigger: Value, skip_conditions: bool) -> bool {
        let Some(def) = self.defs.read().unwrap().get(id).cloned() else { return false };
        let trace = Arc::new(Mutex::new(Trace {
            id: self.next_trace.fetch_add(1, Ordering::Relaxed),
            started: now_ms(),
            finished: None,
            trigger,
            outcome: "running".into(),
            error: None,
            steps: vec![],
        }));
        {
            let mut traces = self.traces.lock().unwrap();
            let q = traces.entry(id.to_string()).or_default();
            q.push_back(trace.clone());
            while q.len() > MAX_TRACES {
                q.pop_front();
            }
        }
        let mut runners = self.runners.lock().unwrap();
        let runner = runners.entry(id.to_string()).or_default();
        let busy = runner.running.load(Ordering::Relaxed) > 0;
        match def.auto.mode {
            Mode::Single if busy => {
                let mut t = trace.lock().unwrap();
                t.outcome = "skipped".into();
                t.error = Some("already running".into());
                t.finished = Some(now_ms());
                return false;
            }
            Mode::Restart => {
                if let Some((h, old)) = runner.current.take() {
                    h.abort();
                    let mut o = old.lock().unwrap();
                    if o.finished.is_none() {
                        o.outcome = "cancelled".into();
                        o.finished = Some(now_ms());
                    }
                }
            }
            _ => {}
        }
        runner.running.fetch_add(1, Ordering::Relaxed);
        let guard = RunningGuard(runner.running.clone());
        let mode = def.auto.mode;
        let queue = (mode == Mode::Queued).then(|| runner.queue.clone());
        let (app2, me, t2, id2) = (app.clone(), self.clone(), trace.clone(), id.to_string());
        let handle = tokio::spawn(async move {
            let _guard = guard;
            let _turn = match &queue {
                Some(q) => Some(q.lock().await),
                None => None,
            };
            let location = Self::location(&app2).await;
            if !skip_conditions && !Self::check(&app2, &def.auto.conditions, location) {
                let mut t = t2.lock().unwrap();
                t.outcome = "skipped".into();
                t.error = Some("conditions not met".into());
                t.finished = Some(now_ms());
                return;
            }
            let at = now_ms();
            me.last.lock().unwrap().insert(id2.clone(), at);
            let _ = sqlx::query("UPDATE automations SET last_triggered = ? WHERE id = ?").bind(at).bind(&id2).execute(&app2.db).await;
            app2.metrics.automation_runs.fetch_add(1, Ordering::Relaxed);
            let trigger = t2.lock().unwrap().trigger.clone();
            let result = me.run_actions(&app2, &def.auto, &def.auto.actions, &trigger, &t2, location).await;
            let mut t = t2.lock().unwrap();
            t.finished = Some(now_ms());
            match result {
                Ok(true) => t.outcome = "ok".into(),
                Ok(false) => t.outcome = "stopped".into(),
                Err(e) => {
                    app2.metrics.automation_errors.fetch_add(1, Ordering::Relaxed);
                    tracing::warn!(automation = %id2, error = %e, "automation failed");
                    t.outcome = "error".into();
                    t.error = Some(e);
                }
            }
        });
        if mode == Mode::Restart || mode == Mode::Single {
            runner.current = Some((handle.abort_handle(), trace));
        }
        true
    }

    fn record(trace: &Mutex<Trace>, index: usize, a: &Action, ok: bool, detail: Option<String>) {
        trace.lock().unwrap().steps.push(Step { index, action: action_name(a), at: now_ms(), ok, detail });
    }

    /// Execute actions in order. Ok(false) means a condition step stopped the run.
    async fn run_actions(
        self: &Arc<Self>,
        app: &Arc<App>,
        auto: &Automation,
        actions: &[Action],
        trigger: &Value,
        trace: &Mutex<Trace>,
        location: Option<(f64, f64)>,
    ) -> Result<bool, String> {
        for (i, a) in actions.iter().enumerate() {
            match a {
                Action::Call { domain, service, target, data } => {
                    let r = services::call(app, domain, service, target, data.clone()).await.map_err(|e| e.to_string());
                    match r {
                        Ok(results) => {
                            let failed: Vec<String> = results.iter().filter(|r| !r.ok).map(|r| format!("{}: {}", r.entity_id, r.error.clone().unwrap_or_default())).collect();
                            if !failed.is_empty() {
                                Self::record(trace, i, a, false, Some(failed.join("; ")));
                                return Err(failed.join("; "));
                            }
                            Self::record(trace, i, a, true, None);
                        }
                        Err(e) => {
                            Self::record(trace, i, a, false, Some(e.clone()));
                            return Err(e);
                        }
                    }
                }
                Action::Delay { seconds } => {
                    Self::record(trace, i, a, true, None);
                    tokio::time::sleep(Duration::from_secs_f64(*seconds)).await;
                }
                Action::Wait { entity_id, state, for_s, timeout_s, continue_on_timeout } => {
                    let reached = wait_for(app, entity_id, state, for_s.unwrap_or(0), timeout_s.map(Duration::from_secs)).await;
                    Self::record(trace, i, a, reached || *continue_on_timeout, (!reached).then(|| "timed out".to_string()));
                    if !reached && !continue_on_timeout {
                        return Ok(false);
                    }
                }
                Action::Shopping { name } => {
                    let result = crate::household::add_item(app, name).await.map_err(|e| e.to_string());
                    Self::record(trace, i, a, result.is_ok(), result.clone().err());
                    result?;
                }
                Action::Notify { message, title } => {
                    self.notify(app, message.clone(), title.clone(), &auto.name);
                    Self::record(trace, i, a, true, None);
                }
                Action::Scene { scene_id } => match crate::scenes::apply(app, scene_id, None).await {
                    Ok(r) if r.iter().all(|x| x.ok) => Self::record(trace, i, a, true, None),
                    Ok(r) => {
                        let msg = r.iter().filter(|x| !x.ok).map(|x| format!("{}: {}", x.entity_id, x.error.clone().unwrap_or_default())).collect::<Vec<_>>().join("; ");
                        Self::record(trace, i, a, false, Some(msg.clone()));
                        return Err(msg);
                    }
                    Err(e) => {
                        Self::record(trace, i, a, false, Some(e.to_string()));
                        return Err(e.to_string());
                    }
                },
                Action::Condition { conditions } => {
                    let ok = Self::check(app, conditions, location);
                    Self::record(trace, i, a, ok, (!ok).then(|| "condition not met".to_string()));
                    if !ok {
                        return Ok(false);
                    }
                }
                Action::Lua { code } => {
                    let states: HashMap<String, Arc<State>> = app.states.all().into_iter().collect();
                    let (code, trig) = (code.clone(), trigger.clone());
                    let out = tokio::task::spawn_blocking(move || lua::run(&code, states, trig)).await.map_err(|e| e.to_string())?;
                    let out = match out {
                        Ok(o) => o,
                        Err(e) => {
                            Self::record(trace, i, a, false, Some(e.clone()));
                            return Err(e);
                        }
                    };
                    for (domain, service, ids, data) in &out.calls {
                        let t = Target { entity_id: ids.clone(), area_id: vec![] };
                        if let Err(e) = services::call(app, domain, service, &t, data.clone()).await {
                            Self::record(trace, i, a, false, Some(e.to_string()));
                            return Err(e.to_string());
                        }
                    }
                    for (m, t) in out.notifications {
                        self.notify(app, m, t, &auto.name);
                    }
                    let detail = (!out.logs.is_empty()).then(|| out.logs.join("\n"));
                    Self::record(trace, i, a, true, detail);
                    if out.result == Value::Bool(false) {
                        return Ok(false);
                    }
                }
            }
        }
        Ok(true)
    }

    pub fn notify(&self, app: &App, message: String, title: Option<String>, source: &str) {
        let n = Notification { at: now_ms(), title, message, source: source.to_string() };
        app.bus.send(Event::Notification { title: n.title.clone(), message: n.message.clone() });
        let mut q = self.notifications.lock().unwrap();
        q.push_back(n);
        while q.len() > MAX_NOTIFICATIONS {
            q.pop_front();
        }
    }

    /// Background tasks: event-driven triggers and the clock scheduler.
    pub fn start(self: &Arc<Self>, app: &Arc<App>) {
        // Subscribe before startup helpers can publish a recovered timer deadline.
        let events = app.bus.subscribe();
        tokio::spawn(self.clone().listen(app.clone(), events));
        tokio::spawn(self.clone().schedule(app.clone()));
    }

    async fn listen(self: Arc<Self>, app: Arc<App>, mut rx: tokio::sync::broadcast::Receiver<Event>) {
        loop {
            let ev = tokio::select! {
                ev = rx.recv() => ev,
                _ = app.shutdown.cancelled() => return,
            };
            match ev {
                Ok(Event::State(c)) => self.on_state(&app, &c),
                Ok(Event::Device { entity_id, event, data }) => {
                    for d in self.enabled() {
                        let hit = d.auto.triggers.iter().any(|t| {
                            matches!(t, Trigger::Event { entity_id: e, event: ev } if *e == entity_id && ev.as_ref().is_none_or(|x| *x == event))
                        });
                        if hit {
                            self.fire(&app, &d.auto.id, json!({"type": "event", "entity_id": entity_id, "event": event, "data": data}), false);
                        }
                    }
                }
                Ok(_) => {}
                Err(RecvError::Lagged(n)) => tracing::warn!(missed = n, "automation engine lagged behind events"),
                Err(RecvError::Closed) => return,
            }
        }
    }

    fn on_state(self: &Arc<Self>, app: &Arc<App>, c: &Arc<StateChange>) {
        // A pending "for N seconds" hold is cancelled when the state moves away.
        {
            let defs = self.defs.read().unwrap();
            let mut holds = self.holds.lock().unwrap();
            holds.retain(|(aid, idx), h| {
                let t = defs.get(aid).and_then(|d| d.auto.triggers.get(*idx));
                let keep = match t {
                    Some(t @ Trigger::State { entity_id, .. }) if *entity_id == c.entity_id => still_holds(t, c.new.as_deref()),
                    Some(_) => true,
                    None => false,
                };
                if !keep {
                    h.abort();
                }
                keep
            });
        }
        for d in self.enabled() {
            for (idx, t) in d.auto.triggers.iter().enumerate() {
                if !state_trigger_matches(t, c) {
                    continue;
                }
                let data = json!({
                    "type": "state",
                    "entity_id": c.entity_id,
                    "from": c.old.as_ref().map(|s| s.value.clone()),
                    "to": c.new.as_ref().map(|s| s.value.clone()),
                });
                match t {
                    Trigger::State { for_s: Some(secs), .. } if *secs > 0 => {
                        let (me, app2, id, secs) = (self.clone(), app.clone(), d.auto.id.clone(), *secs);
                        let key = (id.clone(), idx);
                        let h = tokio::spawn(async move {
                            tokio::time::sleep(Duration::from_secs(secs)).await;
                            me.holds.lock().unwrap().remove(&(id.clone(), idx));
                            me.fire(&app2, &id, data, false);
                        });
                        if let Some(old) = self.holds.lock().unwrap().insert(key, h.abort_handle()) {
                            old.abort();
                        }
                    }
                    _ => {
                        self.fire(app, &d.auto.id, data, false);
                    }
                }
                break; // one trigger per automation per change
            }
        }
    }

    async fn schedule(self: Arc<Self>, app: Arc<App>) {
        loop {
            let now = Local::now();
            let location = Self::location(&app).await;
            let mut next: Option<(DateTime<Local>, Vec<(String, usize)>)> = None;
            for d in self.enabled() {
                for (idx, t) in d.auto.triggers.iter().enumerate() {
                    let Some(at) = next_fire(t, now, location) else { continue };
                    match &mut next {
                        Some((best, who)) if at == *best => who.push((d.auto.id.clone(), idx)),
                        Some((best, _)) if at > *best => {}
                        _ => next = Some((at, vec![(d.auto.id.clone(), idx)])),
                    }
                }
            }
            let sleep = match &next {
                // Re-plan at least hourly: clock changes, DST, location edits.
                Some((at, _)) => (*at - now).to_std().unwrap_or_default().min(Duration::from_secs(3600)),
                None => Duration::from_secs(3600),
            };
            tokio::select! {
                _ = tokio::time::sleep(sleep) => {
                    if let Some((at, who)) = next {
                        if Local::now() + chrono::Duration::milliseconds(50) >= at {
                            for (id, idx) in who {
                                self.fire(&app, &id, json!({"type": "time", "trigger": idx, "at": at.to_rfc3339()}), false);
                            }
                            // Don't fire the same instant twice.
                            tokio::time::sleep(Duration::from_millis(1100)).await;
                        }
                    }
                }
                _ = self.reschedule.notified() => {}
                _ = app.shutdown.cancelled() => return,
            }
        }
    }
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

/// Wait until `entity_id` has one of `states` for `hold_s` seconds, or time out.
pub async fn wait_for(app: &App, entity_id: &str, states: &[Value], hold_s: u64, timeout: Option<Duration>) -> bool {
    let mut rx = app.bus.subscribe();
    let matches = |s: Option<Arc<State>>| s.is_some_and(|s| states.iter().any(|w| same(&s.value, w)));
    let deadline = timeout.map(|t| tokio::time::Instant::now() + t);
    let mut ok_since = matches(app.states.get(entity_id)).then(tokio::time::Instant::now);
    loop {
        if let Some(since) = ok_since {
            if since.elapsed() >= Duration::from_secs(hold_s) {
                return true;
            }
        }
        let until_hold = ok_since.map(|s| (s + Duration::from_secs(hold_s)).saturating_duration_since(tokio::time::Instant::now()));
        let until_deadline = deadline.map(|d| d.saturating_duration_since(tokio::time::Instant::now()));
        let wake = match (until_hold, until_deadline) {
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => Duration::from_secs(86_400),
        };
        tokio::select! {
            ev = rx.recv() => match ev {
                Ok(Event::State(c)) if c.entity_id == entity_id => {
                    let now_ok = matches(c.new.clone());
                    ok_since = match (now_ok, ok_since) {
                        (true, Some(s)) => Some(s),
                        (true, None) => Some(tokio::time::Instant::now()),
                        (false, _) => None,
                    };
                }
                Err(RecvError::Closed) => return false,
                _ => {}
            },
            _ = tokio::time::sleep(wake) => {
                if ok_since.is_some_and(|s| s.elapsed() >= Duration::from_secs(hold_s)) {
                    return true;
                }
                if deadline.is_some_and(|d| tokio::time::Instant::now() >= d) {
                    return false;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::State;

    fn change(id: &str, old: Option<Value>, new: Value) -> StateChange {
        let s = |v: Value| Arc::new(State { value: v, attributes: Default::default(), last_changed: 0, last_updated: 0 });
        StateChange { entity_id: id.into(), old: old.map(s), new: Some(s(new)) }
    }

    fn trig(v: Value) -> Trigger {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn state_trigger_matching() {
        let motion = trig(json!({"type": "state", "entity_id": "binary_sensor.m", "to": "on"}));
        assert!(state_trigger_matches(&motion, &change("binary_sensor.m", Some(json!("off")), json!("on"))));
        assert!(!state_trigger_matches(&motion, &change("binary_sensor.m", Some(json!("on")), json!("off"))));
        assert!(!state_trigger_matches(&motion, &change("binary_sensor.other", Some(json!("off")), json!("on"))));

        let any = trig(json!({"type": "state", "entity_id": "light.a"}));
        assert!(state_trigger_matches(&any, &change("light.a", Some(json!("off")), json!("on"))));
        assert!(!state_trigger_matches(&any, &change("light.a", Some(json!("on")), json!("unavailable"))));

        let from = trig(json!({"type": "state", "entity_id": "lock.d", "from": "locked"}));
        assert!(state_trigger_matches(&from, &change("lock.d", Some(json!("locked")), json!("unlocked"))));
        assert!(!state_trigger_matches(&from, &change("lock.d", None, json!("unlocked"))));
    }

    #[test]
    fn numeric_triggers_fire_on_crossing() {
        let hot = trig(json!({"type": "state", "entity_id": "sensor.t", "above": 25}));
        assert!(state_trigger_matches(&hot, &change("sensor.t", Some(json!(24.9)), json!(25.5))));
        assert!(!state_trigger_matches(&hot, &change("sensor.t", Some(json!(25.5)), json!(26))));
        assert!(!state_trigger_matches(&hot, &change("sensor.t", Some(json!(20)), json!(24))));
    }

    #[test]
    fn clock_triggers() {
        let after = Local.with_ymd_and_hms(2024, 6, 21, 8, 0, 0).unwrap(); // Friday
        let t = trig(json!({"type": "time", "at": "07:30"}));
        assert_eq!(next_fire(&t, after, None).unwrap(), Local.with_ymd_and_hms(2024, 6, 22, 7, 30, 0).unwrap());
        let weekdays = trig(json!({"type": "time", "at": "07:30", "weekdays": ["mon"]}));
        assert_eq!(next_fire(&weekdays, after, None).unwrap(), Local.with_ymd_and_hms(2024, 6, 24, 7, 30, 0).unwrap());
        let cron = trig(json!({"type": "cron", "expr": "0 */15 * * * *"}));
        assert_eq!(next_fire(&cron, after, None).unwrap(), Local.with_ymd_and_hms(2024, 6, 21, 8, 15, 0).unwrap());
        let sun = trig(json!({"type": "sun", "event": "sunset"}));
        assert!(next_fire(&sun, after, None).is_none());
        assert!(next_fire(&sun, after, Some((52.52, 13.405))).is_some());
    }
}
