//! `port` calls a binding-mapped backend and stores the result on hop state.

use crate::run::{PortHost, RunError};
use crate::types::{GraphError, NodeDef, OverlayBinding};
use serde_json::{Map, Value};

pub const NAME: &str = "port";

pub fn compile(graph_id: &str, node: &NodeDef) -> Result<(), GraphError> {
    if node.port.as_deref().unwrap_or("").is_empty() {
        return Err(GraphError::Invalid(format!(
            "graph `{graph_id}` port node `{}` is missing `port`",
            node.id
        )));
    }
    Ok(())
}

pub async fn execute(
    node: &NodeDef,
    binding: &OverlayBinding,
    state: &mut Map<String, Value>,
    ports: &dyn PortHost,
) -> Result<(), RunError> {
    let port = node
        .port
        .clone()
        .ok_or_else(|| RunError::Failed(format!("port node `{}` is missing `port`", node.id)))?;
    let target = binding.ports.get(&port).ok_or_else(|| {
        RunError::Failed(format!(
            "overlay `{}` + `{}` has no mapping for port `{port}`",
            binding.agent, binding.skill
        ))
    })?;
    let result = ports.call_port(&port, target, state).await?;
    state.insert("last_port".into(), Value::String(port.clone()));
    state.insert(port, result);
    Ok(())
}
