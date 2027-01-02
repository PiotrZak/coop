//! G1 `draft_sections`: lift the last port result and build `draft.sections`.

use serde_json::{json, Map, Value};

pub const NAME: &str = "draft_sections";

pub fn execute(state: &mut Map<String, Value>) {
    if let Some(port) = state
        .get("last_port")
        .and_then(Value::as_str)
        .map(str::to_string)
    {
        if let Some(Value::Object(native)) = state.get(&port).cloned() {
            for (key, value) in native {
                state.entry(key).or_insert(value);
            }
        }
    }
    let mut sections = Vec::new();
    if let Some(body) = state.get("draftBody").cloned() {
        sections.push(json!({
            "id": "body",
            "title": "Draft body",
            "text": body,
        }));
    }
    if let Some(Value::Object(clauses)) = state.get("clauses").cloned() {
        for (id, text) in clauses {
            sections.push(json!({
                "id": id,
                "title": id,
                "text": text,
            }));
        }
    }
    state.insert("draft".into(), json!({ "sections": sections }));
}
