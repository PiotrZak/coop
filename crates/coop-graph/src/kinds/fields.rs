//! Shared hop-state field helpers for node kinds.

use serde_json::{Map, Value};

pub fn copy_alias(state: &mut Map<String, Value>, from: &str, to: &str) {
    if !state.contains_key(to) {
        if let Some(value) = state.get(from).cloned() {
            state.insert(to.into(), value);
        }
    }
}

pub fn string_field(state: &Map<String, Value>, key: &str) -> Option<String> {
    match state.get(key) {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

pub fn int_field(state: &Map<String, Value>, key: &str) -> Option<i64> {
    match state.get(key) {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_u64().map(|v| v as i64)),
        Some(Value::String(s)) => s.parse().ok(),
        _ => None,
    }
}
