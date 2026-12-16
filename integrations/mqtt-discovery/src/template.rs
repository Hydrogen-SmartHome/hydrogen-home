//! A tiny evaluator for the value templates used in MQTT discovery configs.
//!
//! Supports the expressions devices actually ship with:
//! `{{ value }}`, `{{ value_json.a.b }}`, `{{ value_json['a'].b[0] }}`, with filters
//! `float`, `int`, `round(n)`, `default(x)`, `lower`, `upper`, `string`, `abs`,
//! and multiplication/division by a constant (`{{ value_json.x / 10 }}`).
//! Anything else (`{% if %}` blocks, function calls) is reported as unsupported.

use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct Template {
    path: Vec<Seg>,
    root_json: bool,
    ops: Vec<Op>,
}

#[derive(Debug, Clone, PartialEq)]
enum Seg {
    Key(String),
    Index(usize),
}

#[derive(Debug, Clone, PartialEq)]
enum Op {
    Float(Option<f64>),
    Int(Option<i64>),
    Round(u32),
    Default(Value),
    Lower,
    Upper,
    String,
    Abs,
    Mul(f64),
    Div(f64),
}

fn parse_literal(s: &str) -> Option<Value> {
    let s = s.trim();
    if (s.starts_with('\'') && s.ends_with('\'') || s.starts_with('"') && s.ends_with('"')) && s.len() >= 2 {
        return Some(Value::String(s[1..s.len() - 1].to_string()));
    }
    match s {
        "true" | "True" => return Some(Value::Bool(true)),
        "false" | "False" => return Some(Value::Bool(false)),
        "none" | "None" => return Some(Value::Null),
        _ => {}
    }
    s.parse::<f64>().ok().map(num)
}

fn num(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9e15 {
        Value::from(n as i64)
    } else {
        serde_json::Number::from_f64(n).map(Value::Number).unwrap_or(Value::Null)
    }
}

impl Template {
    pub fn parse(src: &str) -> Result<Self, String> {
        let s = src.trim();
        let inner = s
            .strip_prefix("{{")
            .and_then(|r| r.strip_suffix("}}"))
            .ok_or_else(|| format!("unsupported template: {src}"))?
            .trim();
        if inner.contains("{{") || inner.contains("{%") {
            return Err(format!("unsupported template: {src}"));
        }
        let mut pieces = inner.split('|');
        let mut head = pieces.next().unwrap_or("").trim().to_string();
        let mut ops = Vec::new();

        // Arithmetic with a constant: value_json.x / 10, value * 0.1
        for (sym, is_div) in [(" / ", true), ("/", true), (" * ", false), ("*", false)] {
            if let Some((l, r)) = head.split_once(sym) {
                let k: f64 = r.trim().trim_end_matches(')').parse().map_err(|_| format!("unsupported template: {src}"))?;
                ops.push(if is_div { Op::Div(k) } else { Op::Mul(k) });
                head = l.trim().trim_start_matches('(').trim().to_string();
                break;
            }
        }

        let (root_json, rest) = if let Some(r) = head.strip_prefix("value_json") {
            (true, r)
        } else if let Some(r) = head.strip_prefix("value") {
            (false, r)
        } else {
            return Err(format!("unsupported template: {src}"));
        };
        let mut path = Vec::new();
        let b = rest.as_bytes();
        let mut i = 0;
        while i < b.len() {
            match b[i] {
                b'.' => {
                    let start = i + 1;
                    let mut j = start;
                    while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_' || b[j] == b'-') {
                        j += 1;
                    }
                    if j == start {
                        return Err(format!("unsupported template: {src}"));
                    }
                    path.push(Seg::Key(rest[start..j].to_string()));
                    i = j;
                }
                b'[' => {
                    let end = rest[i..].find(']').map(|e| e + i).ok_or_else(|| format!("unsupported template: {src}"))?;
                    let inner = rest[i + 1..end].trim();
                    match parse_literal(inner) {
                        Some(Value::String(k)) => path.push(Seg::Key(k)),
                        Some(Value::Number(n)) if n.as_u64().is_some() => path.push(Seg::Index(n.as_u64().unwrap() as usize)),
                        _ => return Err(format!("unsupported template: {src}")),
                    }
                    i = end + 1;
                }
                b' ' => i += 1,
                _ => return Err(format!("unsupported template: {src}")),
            }
        }
        if !root_json && !path.is_empty() {
            return Err(format!("unsupported template: {src}"));
        }
        for f in pieces {
            let f = f.trim();
            let (name, arg) = match f.split_once('(') {
                Some((n, a)) => (n.trim(), Some(a.trim_end_matches(')').trim())),
                None => (f, None),
            };
            let arg_val = arg.filter(|a| !a.is_empty()).and_then(parse_literal);
            ops.push(match name {
                "float" => Op::Float(arg_val.and_then(|v| v.as_f64())),
                "int" => Op::Int(arg_val.and_then(|v| v.as_f64()).map(|v| v as i64)),
                "round" => Op::Round(arg_val.and_then(|v| v.as_u64()).unwrap_or(0) as u32),
                "default" => Op::Default(arg_val.unwrap_or(Value::Null)),
                "lower" => Op::Lower,
                "upper" => Op::Upper,
                "string" => Op::String,
                "abs" => Op::Abs,
                "trim" => Op::String,
                _ => return Err(format!("unsupported filter {name} in {src}")),
            });
        }
        // Arithmetic binds tighter than the filter chain only when written first; keep order.
        ops.sort_by_key(|o| !matches!(o, Op::Mul(_) | Op::Div(_)));
        Ok(Template { path, root_json, ops })
    }

    /// Render against a raw MQTT payload. Returns `None` when the path is missing and
    /// no default is given (the message doesn't concern this entity).
    pub fn render(&self, payload: &str) -> Option<Value> {
        let mut v: Option<Value> = if self.root_json {
            let mut cur: Value = serde_json::from_str(payload).ok()?;
            let mut ok = true;
            for seg in &self.path {
                let next = match seg {
                    Seg::Key(k) => cur.get(k).cloned(),
                    Seg::Index(i) => cur.get(*i).cloned(),
                };
                match next {
                    Some(n) => cur = n,
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
            ok.then_some(cur)
        } else {
            Some(Value::String(payload.to_string()))
        };
        for op in &self.ops {
            v = match (op, v) {
                (Op::Default(d), None | Some(Value::Null)) => Some(d.clone()),
                (Op::Default(_), some) => some,
                (_, None) => None,
                (Op::Float(d), Some(x)) => as_f64(&x).map(num).or(d.map(num)),
                (Op::Int(d), Some(x)) => as_f64(&x).map(|f| Value::from(f.trunc() as i64)).or(d.map(Value::from)),
                (Op::Round(n), Some(x)) => as_f64(&x).map(|f| {
                    let m = 10f64.powi(*n as i32);
                    num((f * m).round() / m)
                }),
                (Op::Mul(k), Some(x)) => as_f64(&x).map(|f| num(f * k)),
                (Op::Div(k), Some(x)) => as_f64(&x).map(|f| num(f / k)),
                (Op::Abs, Some(x)) => as_f64(&x).map(|f| num(f.abs())),
                (Op::Lower, Some(x)) => Some(Value::String(as_string(&x).to_lowercase())),
                (Op::Upper, Some(x)) => Some(Value::String(as_string(&x).to_uppercase())),
                (Op::String, Some(x)) => Some(Value::String(as_string(&x).trim().to_string())),
            };
        }
        v
    }
}

pub fn as_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    }
}

pub fn as_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn r(t: &str, p: &str) -> Option<Value> {
        Template::parse(t).unwrap().render(p)
    }

    #[test]
    fn paths() {
        assert_eq!(r("{{ value_json.temperature }}", r#"{"temperature": 21.5}"#), Some(json!(21.5)));
        assert_eq!(r("{{value_json['ENERGY'].Power}}", r#"{"ENERGY": {"Power": 12}}"#), Some(json!(12)));
        assert_eq!(r("{{ value_json.a[1] }}", r#"{"a": [1, 2]}"#), Some(json!(2)));
        assert_eq!(r("{{ value }}", "ON"), Some(json!("ON")));
        assert_eq!(r("{{ value_json.missing }}", "{}"), None);
        assert_eq!(r("{{ value_json.x }}", "not json"), None);
    }

    #[test]
    fn filters_and_math() {
        assert_eq!(r("{{ value_json.t | float | round(1) }}", r#"{"t": "21.47"}"#), Some(json!(21.5)));
        assert_eq!(r("{{ value | int }}", "42.9"), Some(json!(42)));
        assert_eq!(r("{{ value_json.x / 10 }}", r#"{"x": 215}"#), Some(json!(21.5)));
        assert_eq!(r("{{ value_json.s | lower }}", r#"{"s": "ON"}"#), Some(json!("on")));
        assert_eq!(r("{{ value_json.m | default('none') }}", "{}"), Some(json!("none")));
        assert_eq!(r("{{ value | float(0) }}", "nan-ish"), Some(json!(0)));
    }

    #[test]
    fn unsupported() {
        assert!(Template::parse("{% if value == 'x' %}on{% endif %}").is_err());
        assert!(Template::parse("{{ states('sensor.x') }}").is_err());
        assert!(Template::parse("{{ value_json.x | magic }}").is_err());
    }
}
