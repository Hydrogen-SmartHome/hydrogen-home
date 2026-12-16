//! Sandboxed Lua for advanced automations.
//!
//! Each run gets a fresh interpreter with only the table/string/math/utf8 libraries,
//! no file, OS or module access, a memory cap and a wall-clock budget enforced from
//! an instruction hook. Scripts read states and queue service calls; the engine runs
//! the queued calls after the script returns.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mlua::{HookTriggers, Lua, LuaOptions, LuaSerdeExt, StdLib, Value as LuaValue, VmState};
use serde_json::Value;

use crate::model::State;

pub const MEMORY_LIMIT: usize = 8 * 1024 * 1024;
pub const TIME_LIMIT: Duration = Duration::from_millis(500);

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Output {
    /// (domain, service, entity ids, data)
    pub calls: Vec<(String, String, Vec<String>, Value)>,
    pub notifications: Vec<(String, Option<String>)>,
    pub logs: Vec<String>,
    pub result: Value,
}

pub fn run(code: &str, states: HashMap<String, Arc<State>>, trigger: Value) -> Result<Output, String> {
    run_with_limits(code, states, trigger, MEMORY_LIMIT, TIME_LIMIT)
}

pub fn run_with_limits(code: &str, states: HashMap<String, Arc<State>>, trigger: Value, mem: usize, time: Duration) -> Result<Output, String> {
    let lua = Lua::new_with(StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8, LuaOptions::new()).map_err(|e| e.to_string())?;
    lua.set_memory_limit(mem).map_err(|e| e.to_string())?;
    let started = Instant::now();
    lua.set_hook(HookTriggers::new().every_nth_instruction(1000), move |_, _| {
        if started.elapsed() > time {
            Err(mlua::Error::runtime("script exceeded its time limit"))
        } else {
            Ok(VmState::Continue)
        }
    });

    let out = Arc::new(Mutex::new(Output::default()));
    let res = (|| -> mlua::Result<Value> {
        let g = lua.globals();
        for name in ["dofile", "loadfile", "load", "require", "collectgarbage", "rawset", "rawget", "setmetatable", "getmetatable"] {
            g.set(name, LuaValue::Nil)?;
        }
        let h2 = lua.create_table()?;
        let states = Arc::new(states);

        let s = states.clone();
        h2.set("state", lua.create_function(move |lua, id: String| match s.get(&id) {
            Some(st) => lua.to_value(&st.value),
            None => Ok(LuaValue::Nil),
        })?)?;
        let s = states.clone();
        h2.set("attr", lua.create_function(move |lua, (id, key): (String, String)| {
            match s.get(&id).and_then(|st| st.attributes.get(&key)) {
                Some(v) => lua.to_value(v),
                None => Ok(LuaValue::Nil),
            }
        })?)?;
        let s = states.clone();
        h2.set("changed_ago", lua.create_function(move |_, id: String| {
            Ok(s.get(&id).map(|st| (crate::util::now_ms() - st.last_changed) as f64 / 1000.0))
        })?)?;

        let o = out.clone();
        h2.set("call", lua.create_function(move |lua, (target, data): (String, Option<LuaValue>)| {
            // h2.call("light.turn_on", {entity_id = "light.x", brightness = 200})
            let (domain, service) = target.split_once('.').ok_or_else(|| mlua::Error::runtime("use h2.call(\"domain.service\", {...})"))?;
            let mut data: Value = match data {
                Some(d) => lua.from_value(d)?,
                None => Value::Object(Default::default()),
            };
            let ids = match data.as_object_mut().and_then(|m| m.remove("entity_id")) {
                Some(Value::String(s)) => vec![s],
                Some(Value::Array(a)) => a.into_iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
                _ => return Err(mlua::Error::runtime("h2.call needs entity_id")),
            };
            let mut out = o.lock().unwrap();
            if out.calls.len() >= 100 {
                return Err(mlua::Error::runtime("too many calls from one script"));
            }
            out.calls.push((domain.to_string(), service.to_string(), ids, data));
            Ok(())
        })?)?;
        let o = out.clone();
        h2.set("notify", lua.create_function(move |_, (message, title): (String, Option<String>)| {
            o.lock().unwrap().notifications.push((message, title));
            Ok(())
        })?)?;
        let o = out.clone();
        let log = lua.create_function(move |_, msg: LuaValue| {
            let text = match msg {
                LuaValue::String(s) => s.to_string_lossy().to_string(),
                other => format!("{other:?}"),
            };
            let mut out = o.lock().unwrap();
            if out.logs.len() < 200 {
                out.logs.push(text);
            }
            Ok(())
        })?;
        h2.set("log", log.clone())?;
        g.set("print", log)?;
        h2.set("trigger", lua.to_value(&trigger)?)?;
        h2.set("now", crate::util::now_ms() as f64 / 1000.0)?;
        g.set("h2", h2)?;

        let ret: LuaValue = lua.load(code).set_name("automation").set_mode(mlua::ChunkMode::Text).eval()?;
        Ok(lua.from_value(ret).unwrap_or(Value::Null))
    })();

    let mut o = out.lock().unwrap().clone();
    match res {
        Ok(v) => {
            o.result = v;
            Ok(o)
        }
        Err(e) => Err(match e {
            mlua::Error::MemoryError(_) => "script exceeded its memory limit".to_string(),
            e => e.to_string().lines().next().unwrap_or("Lua error").to_string(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn states() -> HashMap<String, Arc<State>> {
        HashMap::from([(
            "sensor.t".to_string(),
            Arc::new(State { value: json!(23.5), attributes: json!({"unit": "C"}).as_object().unwrap().clone(), last_changed: 0, last_updated: 0 }),
        )])
    }

    #[test]
    fn reads_state_and_queues_calls() {
        let code = r#"
            local t = h2.state("sensor.t")
            if t > 22 then
                h2.call("light.turn_on", {entity_id = "light.fan", brightness = 128})
                h2.notify("Warm: " .. t, "Climate")
            end
            print("checked " .. h2.attr("sensor.t", "unit"))
            return h2.trigger.to
        "#;
        let o = run(code, states(), json!({"to": "on"})).unwrap();
        assert_eq!(o.calls, vec![("light".into(), "turn_on".into(), vec!["light.fan".into()], json!({"brightness": 128}))]);
        assert_eq!(o.notifications[0].0, "Warm: 23.5");
        assert_eq!(o.logs, vec!["checked C"]);
        assert_eq!(o.result, json!("on"));
    }

    #[test]
    fn sandbox_blocks_escape_hatches() {
        for code in ["os.execute('ls')", "io.open('/etc/passwd')", "require('os')", "load('return 1')()", "dofile('/etc/passwd')", "debug.getinfo(1)"] {
            assert!(run(code, states(), Value::Null).is_err(), "{code} should fail");
        }
    }

    #[test]
    fn limits_cpu_and_memory() {
        let e = run_with_limits("while true do end", states(), Value::Null, MEMORY_LIMIT, Duration::from_millis(50)).unwrap_err();
        assert!(e.contains("time limit"), "{e}");
        let e = run("local t = {} for i = 1, 1e8 do t[i] = string.rep('x', 64) .. i end", states(), Value::Null).unwrap_err();
        assert!(e.contains("memory") || e.contains("time limit"), "{e}");
    }

    #[test]
    fn errors_are_reported() {
        let e = run("h2.call('nope')", states(), Value::Null).unwrap_err();
        assert!(e.contains("domain.service"), "{e}");
        assert!(run("this is not lua", states(), Value::Null).is_err());
    }
}
