//! Household helpers are ordinary registry entities, so automations, history and
//! WebSocket clients see the same state as the dashboard.
use crate::{
    api::{Admin, ApiError, ApiResult, AppState, CurrentUser},
    model::{Entity, EntityKind as Kind},
    registry::EntitySpec,
    state::{AttrMode, Event},
    util::now_ms,
    App,
};
use axum::{
    extract::{Path, State},
    Json,
};
use chrono::{Datelike, Timelike};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

const SOURCE: &str = "local:helpers";

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Helper {
    Group {
        members: Vec<String>,
        all: bool,
    },
    Calculation {
        members: Vec<String>,
        operation: Operation,
    },
    Schedule {
        blocks: Vec<Block>,
    },
    Timer {
        seconds: i64,
        #[serde(default)]
        clock: Clock,
    },
}
#[derive(Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Operation {
    Average,
    Sum,
    Difference,
}
#[derive(Serialize, Deserialize)]
struct Block {
    day: u32,
    start: u32,
    end: u32,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Clock {
    Running(i64),
    Paused(i64),
    #[default]
    Canceled,
}

impl Clock {
    fn control(&mut self, action: &str, now: i64, seconds: i64) -> ApiResult<()> {
        *self = match (&*self, action) {
            (Self::Running(end), "pause") if *end > now => Self::Paused(end - now),
            (Self::Paused(left), "resume") => Self::Running(now + left),
            (Self::Running(end), "extend") if *end > now => Self::Running(end + 60000),
            (Self::Paused(left), "extend") => Self::Paused(left + 60000),
            (_, "cancel") => Self::Canceled,
            (_, "start") => Self::Running(now + seconds * 1000),
            _ => {
                return Err(ApiError::bad_request(
                    "Timer has changed. Check its current state.",
                ))
            }
        };
        Ok(())
    }
}

fn sources(app: &App, ids: &[String], kinds: &[Kind]) -> ApiResult<Vec<Entity>> {
    if ids.len() < 2
        || ids.len() > 128
        || ids.iter().collect::<std::collections::HashSet<_>>().len() != ids.len()
    {
        return Err(ApiError::bad_request("Select 2–128 distinct devices"));
    }
    ids.iter()
        .map(|id| {
            app.registry
                .entity(id)
                .filter(|e| e.integration != SOURCE && kinds.contains(&e.kind))
                .ok_or_else(|| ApiError::bad_request("Invalid source device"))
        })
        .collect()
}

#[derive(Deserialize)]
pub struct Input {
    id: Option<String>,
    name: String,
    #[serde(flatten)]
    helper: Helper,
}

fn spec(
    name: String,
    uid: String,
    kind: Kind,
    unit: Option<String>,
    helper: &Helper,
) -> EntitySpec {
    EntitySpec {
        unique_id: uid,
        kind,
        name,
        object_id: None,
        device_unique_id: None,
        icon: None,
        device_class: None,
        unit,
        capabilities: json!(helper),
    }
}

pub async fn create(
    State(app): State<AppState>,
    _: Admin,
    Json(mut input): Json<Input>,
) -> ApiResult<Json<Entity>> {
    let name = input.name.trim().to_owned();
    if name.is_empty() || name.len() > 160 {
        return Err(ApiError::bad_request("Enter a short name"));
    }
    let mut unit = None;
    let kind = match &mut input.helper {
        Helper::Group { members, .. } => {
            sources(&app, members, &[Kind::Light, Kind::Switch])?;
            Kind::Switch
        }
        Helper::Calculation { members, operation } => {
            let entities = sources(&app, members, &[Kind::Sensor])?;
            unit = entities[0].unit.clone();
            if entities.iter().any(|e| e.unit != unit)
                || (*operation == Operation::Difference && members.len() != 2)
            {
                return Err(ApiError::bad_request(
                    "Use matching units and exactly two inputs for a difference",
                ));
            }
            Kind::Sensor
        }
        Helper::Schedule { blocks } => {
            if blocks.is_empty()
                || blocks.len() > 336
                || blocks
                    .iter()
                    .any(|b| b.day > 6 || b.start >= b.end || b.end > 1440)
            {
                return Err(ApiError::bad_request("Choose valid time blocks"));
            }
            Kind::BinarySensor
        }
        Helper::Timer { seconds, clock } => {
            if !(1..=604800).contains(seconds) {
                return Err(ApiError::bad_request("Choose a duration up to seven days"));
            }
            clock.control("start", now_ms(), *seconds)?;
            Kind::Sensor
        }
    };
    let _guard = app.helper_write.lock().await;
    let uid = if let Some(id) = input.id {
        let old = lookup(&app, &id)?;
        if old.capabilities["type"] != json!(input.helper)["type"]
            || matches!(input.helper, Helper::Timer { .. })
        {
            return Err(ApiError::bad_request(
                "Cannot change helper type or edit a running timer",
            ));
        }
        if old.name != name {
            app.registry
                .update_entity(
                    &id,
                    crate::registry::EntityPatch {
                        name: Some(name.clone()),
                        ..Default::default()
                    },
                )
                .await?;
        }
        old.unique_id
    } else {
        crate::util::random_token()
    };
    let e = app
        .registry
        .upsert_entity(SOURCE, spec(name, uid, kind, unit, &input.helper))
        .await?;
    refresh(&app, &e, &input.helper, local_minute(&app).await);
    Ok(Json(e))
}

fn lookup(app: &App, id: &str) -> ApiResult<Entity> {
    app.registry
        .entity(id)
        .filter(|e| e.integration == SOURCE)
        .ok_or_else(|| ApiError::not_found("Unknown helper"))
}

pub async fn remove(
    State(app): State<AppState>,
    _: Admin,
    Path(id): Path<String>,
) -> ApiResult<Json<bool>> {
    let _guard = app.helper_write.lock().await;
    lookup(&app, &id)?;
    app.registry.delete_entity(&id).await?;
    app.states.remove(&id);
    Ok(Json(true))
}

pub async fn control(
    State(app): State<AppState>,
    _: CurrentUser,
    Path((id, action)): Path<(String, String)>,
) -> ApiResult<Json<Entity>> {
    let _guard = app.helper_write.lock().await;
    let e = lookup(&app, &id)?;
    let Ok(mut h @ Helper::Timer { .. }) = serde_json::from_value(e.capabilities.clone()) else {
        return Err(ApiError::bad_request("Expected a timer"));
    };
    if let Helper::Timer { clock, seconds } = &mut h {
        clock.control(&action, now_ms(), *seconds)?;
    }
    let updated = app
        .registry
        .upsert_entity(SOURCE, spec(e.name, e.unique_id, e.kind, None, &h))
        .await?;
    refresh(&app, &updated, &h, (0, 0));
    Ok(Json(updated))
}

fn minute(t: impl Datelike + Timelike) -> (u32, u32) {
    (
        t.weekday().num_days_from_monday(),
        t.hour() * 60 + t.minute(),
    )
}
async fn local_minute(app: &App) -> (u32, u32) {
    let location = crate::db::kv_get_json::<Value>(&app.db, "config.location")
        .await
        .ok()
        .flatten();
    match location
        .as_ref()
        .and_then(|v| v["timezone"].as_str())
        .and_then(|z| z.parse::<chrono_tz::Tz>().ok())
    {
        Some(zone) => minute(chrono::Utc::now().with_timezone(&zone)),
        None => minute(chrono::Local::now()),
    }
}

fn reading(app: &App, h: &Helper, (day, time): (u32, u32)) -> Option<Value> {
    let state = |id: &String| app.states.get(id);
    Some(match h {
        Helper::Group { members, all } => {
            let mut unknown = false;
            for id in members {
                match state(id).as_ref().and_then(|s| s.value.as_str()) {
                    Some("on") if !all => return Some(json!("on")),
                    Some("off") if *all => return Some(json!("off")),
                    Some("on" | "off") => (),
                    _ => unknown = true,
                }
            }
            if unknown {
                return None;
            }
            json!(if *all { "on" } else { "off" })
        }
        Helper::Calculation { members, operation } => {
            let numbers = members
                .iter()
                .map(|id| state(id)?.value.as_f64())
                .collect::<Option<Vec<_>>>()?;
            let sum = numbers.iter().sum::<f64>();
            let result = match operation {
                Operation::Sum => sum,
                Operation::Average => sum / numbers.len() as f64,
                Operation::Difference => numbers[0] - numbers[1],
            };
            if !result.is_finite() {
                return None;
            }
            json!(result)
        }
        Helper::Schedule { blocks } => json!(if blocks
            .iter()
            .any(|b| b.day == day && b.start <= time && time < b.end)
        {
            "on"
        } else {
            "off"
        }),
        Helper::Timer { clock, .. } => json!(match clock {
            Clock::Running(end) if *end > now_ms() => "running",
            Clock::Paused(_) => "paused",
            Clock::Canceled => "canceled",
            _ => "finished",
        }),
    })
}
fn refresh(app: &App, e: &Entity, h: &Helper, when: (u32, u32)) {
    let value = reading(app, h, when).unwrap_or(json!("unavailable"));
    app.states.set(&e.id, value, None, AttrMode::Replace);
}

async fn group_call(app: &App, cmd: crate::services::Command) -> crate::services::Reply {
    let e = lookup(app, &cmd.entity_id).map_err(|_| "Group removed")?;
    let Ok(Helper::Group { members, .. }) = serde_json::from_value(e.capabilities) else {
        return Err("Invalid group".into());
    };
    let devices =
        sources(app, &members, &[Kind::Light, Kind::Switch]).map_err(|_| "Missing group member")?;
    let timeout = Duration::from_millis(app.config.command_timeout_ms);
    let replies = futures_util::future::join_all(
        devices
            .iter()
            .map(|d| app.hub.send(d, &cmd.service, json!({}), timeout)),
    )
    .await;
    let failures = replies.iter().filter(|r| r.is_err()).count();
    if failures > 0 {
        return Err(format!("{failures} group members did not respond"));
    }
    Ok(serde_json::Value::Null)
}

pub fn start(app: AppState) {
    let mut commands = app.hub.register(SOURCE);
    let mut events = app.bus.subscribe();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        let mut when = (0, 0);
        let mut last_minute = 0;
        let mut helpers = Vec::new();
        let mut reload = true;
        loop {
            let changed = tokio::select! {
                _=app.shutdown.cancelled()=>return,
                _=tick.tick()=>None,
                Some((cmd,tx))=commands.recv()=>{
                    let app=app.clone();
                    tokio::spawn(async move{let _=tx.send(group_call(&app,cmd).await);});
                    continue
                }
                event=events.recv()=>match event{
                    Ok(Event::State(s))=>Some(s.entity_id.clone()),
                    Ok(Event::Registry{kind:crate::state::RegistryKind::Entity,..})|Err(_)=>{reload=true;None}
                    _=>continue
                }
            };
            let _guard = app.helper_write.lock().await;
            let current = now_ms() / 60000;
            let minute_changed = current != last_minute;
            if minute_changed {
                when = local_minute(&app).await;
                last_minute = current;
            }
            if reload {
                helpers = app
                    .registry
                    .entities()
                    .into_iter()
                    .filter(|e| e.integration == SOURCE)
                    .filter_map(|e| {
                        serde_json::from_value::<Helper>(e.capabilities.clone())
                            .ok()
                            .map(|h| (e, h))
                    })
                    .collect();
            }
            for (e, h) in &helpers {
                let due = match h {
                    Helper::Schedule { .. } => minute_changed,
                    Helper::Timer { .. } => changed.is_none(),
                    Helper::Group { members, .. } | Helper::Calculation { members, .. } => {
                        changed.as_ref().is_some_and(|id| members.contains(id))
                    }
                };
                if (reload || due)
                    && app
                        .registry
                        .entity(&e.id)
                        .is_some_and(|now| now.capabilities == e.capabilities)
                {
                    refresh(&app, e, h, when);
                }
            }
            reload = false;
        }
    });
}

pub async fn add_item(app: &App, name: &str) -> anyhow::Result<()> {
    let name = name.trim();
    anyhow::ensure!(
        !name.is_empty() && name.len() <= 160,
        "Enter a shopping item up to 160 bytes"
    );
    sqlx::query(
        "INSERT INTO shopping_items(name) VALUES (?) ON CONFLICT(name) DO UPDATE SET done=0",
    )
    .bind(name)
    .execute(&app.db)
    .await?;
    Ok(())
}
pub async fn shopping(State(app): State<AppState>, _: CurrentUser) -> ApiResult<Json<Value>> {
    let rows: Vec<(i64, String, bool)> =
        sqlx::query_as("SELECT id,name,done FROM shopping_items ORDER BY done,id DESC")
            .fetch_all(&app.db)
            .await
            .map_err(anyhow::Error::from)?;
    Ok(Json(json!(rows
        .into_iter()
        .map(|(id, name, done)| json!({"id":id,"name":name,"done":done}))
        .collect::<Vec<_>>())))
}
#[derive(Deserialize)]
pub struct Item {
    name: String,
}
pub async fn add(
    State(app): State<AppState>,
    _: CurrentUser,
    Json(item): Json<Item>,
) -> ApiResult<Json<bool>> {
    add_item(&app, &item.name).await?;
    Ok(Json(true))
}
#[derive(Deserialize)]
pub struct Change {
    done: Option<bool>,
    remove: Option<bool>,
}
pub async fn change(
    State(app): State<AppState>,
    _: CurrentUser,
    Path(id): Path<i64>,
    Json(item): Json<Change>,
) -> ApiResult<Json<bool>> {
    let result = if let Some(done) = item.done {
        sqlx::query("UPDATE shopping_items SET done=? WHERE id=?")
            .bind(done)
            .bind(id)
            .execute(&app.db)
            .await
    } else if item.remove == Some(true) {
        sqlx::query("DELETE FROM shopping_items WHERE id=?")
            .bind(id)
            .execute(&app.db)
            .await
    } else {
        return Err(ApiError::bad_request("Specify done or remove"));
    }
    .map_err(anyhow::Error::from)?;
    Ok(Json(result.rows_affected() > 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        auth::User,
        db,
        services::{call, Target},
        Config,
    };
    fn user() -> User {
        User {
            id: 1,
            username: "ada".into(),
            display_name: "Ada".into(),
            is_admin: true,
        }
    }
    async fn home() -> AppState {
        App::new(Config::default(), db::open_memory().await.unwrap())
            .await
            .unwrap()
    }
    async fn make(app: &AppState, input: Value) -> Entity {
        create(
            State(app.clone()),
            Admin(user()),
            Json(serde_json::from_value(input).unwrap()),
        )
        .await
        .unwrap()
        .0
    }
    #[tokio::test]
    async fn timer_survives_reload() {
        let app = home().await;
        let timer = make(
            &app,
            json!({"name":"Fan","type":"timer","seconds":60,"clock":"canceled"}),
        )
        .await;
        let action = |s: &str| {
            control(
                State(app.clone()),
                CurrentUser(user()),
                Path((timer.id.clone(), s.into())),
            )
        };
        let paused = action("pause").await.unwrap().0;
        let extended = action("extend").await.unwrap().0;
        assert_eq!(
            extended.capabilities["clock"]["paused"].as_i64().unwrap(),
            paused.capabilities["clock"]["paused"].as_i64().unwrap() + 60000
        );
        let resumed = action("resume").await.unwrap().0;
        let restored = App::new(Config::default(), app.db.clone()).await.unwrap();
        assert_eq!(
            lookup(&restored, &timer.id).unwrap().capabilities,
            resumed.capabilities
        );
        let _ = action("cancel").await.unwrap();
        assert_eq!(app.states.get(&timer.id).unwrap().value, "canceled");
        assert!(action("resume").await.is_err());
        assert_eq!(
            reading(
                &app,
                &Helper::Timer {
                    seconds: 60,
                    clock: Clock::Running(1)
                },
                (0, 0)
            ),
            Some(json!("finished"))
        );
    }
    #[tokio::test]
    async fn schedule_and_calculations() {
        let app = home().await;
        let schedule = Helper::Schedule {
            blocks: vec![Block {
                day: 0,
                start: 60,
                end: 120,
            }],
        };
        for (day, time, expected) in [
            (0, 59, "off"),
            (0, 60, "on"),
            (0, 119, "on"),
            (0, 120, "off"),
            (1, 90, "off"),
        ] {
            assert_eq!(reading(&app, &schedule, (day, time)), Some(json!(expected)));
        }
        let utc = chrono::DateTime::parse_from_rfc3339("2026-03-29T01:00:00Z").unwrap();
        assert_eq!(
            minute(utc.with_timezone(&chrono_tz::Europe::Berlin)),
            (6, 180)
        );
        for (id, v) in [("a", 22), ("b", 19)] {
            app.states.set(id, json!(v), None, AttrMode::Replace);
        }
        for (operation, value) in [
            (Operation::Sum, 41.),
            (Operation::Average, 20.5),
            (Operation::Difference, 3.),
        ] {
            let h = Helper::Calculation {
                members: vec!["a".into(), "b".into()],
                operation,
            };
            assert_eq!(reading(&app, &h, (0, 0)), Some(json!(value)));
        }
    }
    #[tokio::test]
    async fn group_commands_and_rules() {
        let app = home().await;
        crate::demo::setup(&app).await.unwrap();
        start(app.clone());
        let members = ["light.living_room_ceiling", "light.kitchen_kitchen_lights"];
        let group = make(
            &app,
            json!({"name":"Main","type":"group","members":members,"all":false}),
        )
        .await;
        assert_eq!(app.states.get(&group.id).unwrap().value, "on");
        let all = make(
            &app,
            json!({"name":"Both","type":"group","members":members,"all":true}),
        )
        .await;
        assert_eq!(app.states.get(&all.id).unwrap().value, "off");
        let target = Target {
            entity_id: vec![group.id],
            ..Default::default()
        };
        let results = call(&app, "switch", "turn_on", &target, json!({}))
            .await
            .unwrap();
        assert!(results[0].ok);
        tokio::time::timeout(Duration::from_secs(2), async {
            while app.states.get(&all.id).unwrap().value != "on" {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        app.shutdown.trigger();
    }
    #[tokio::test]
    async fn low_supply_automation_adds_item_during_schedule() {
        let app = home().await;
        let blocks: Vec<_> = (0..7)
            .map(|day| json!({"day":day,"start":0,"end":1440}))
            .collect();
        let hours = make(
            &app,
            json!({"name":"Hours","type":"schedule","blocks":blocks}),
        )
        .await;
        let edited = make(
            &app,
            json!({"id":hours.id,"name":"All week","type":"schedule","blocks":blocks}),
        )
        .await;
        assert_eq!(edited.id, hours.id);
        assert_eq!(edited.name, "All week");
        app.automations.save(&app,None,json!({
            "name":"Refill","triggers":[{"type":"state","entity_id":"sensor.beans","below":10}],
            "conditions":[{"type":"state","entity_id":hours.id,"state":"on"}],
            "actions":[{"type":"shopping","name":"Coffee"}]
        })).await.unwrap();
        app.automations.start(&app);
        tokio::task::yield_now().await;
        for v in [12, 8] {
            app.states
                .set("sensor.beans", json!(v), None, AttrMode::Replace);
        }
        tokio::time::timeout(Duration::from_secs(2), async {
            while shopping(State(app.clone()), CurrentUser(user()))
                .await
                .unwrap()
                .0[0]["name"]
                != "Coffee"
            {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        app.shutdown.trigger();
    }
    #[tokio::test]
    async fn shared_shopping_reopens_existing_item() {
        let app = home().await;
        add_item(&app, " Milk ").await.unwrap();
        let _ = change(
            State(app.clone()),
            CurrentUser(user()),
            Path(1),
            Json(Change {
                done: Some(true),
                remove: None,
            }),
        )
        .await
        .unwrap();
        add_item(&app, "milk").await.unwrap();
        assert_eq!(
            shopping(State(app), CurrentUser(user())).await.unwrap().0,
            json!([{"id":1,"name":"Milk","done":false}])
        );
    }
}
