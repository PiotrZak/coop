//! Compiled node kinds the overlay runner may execute.
//!
//! Redis graphs name these kinds. Adding a kind is a code change in this
//! module. Generic parameterized tools are a later option, not this slice.

mod assign;
mod draft_sections;
mod fields;
mod ingest;
mod noop;
mod port;
mod volume_band;

use crate::run::{PortHost, RunError};
use crate::types::{GraphError, NodeDef, OverlayBinding};
use serde_json::{Map, Value};

const NAMES: &[&str] = &[
    noop::NAME,
    assign::NAME,
    port::NAME,
    ingest::NAME,
    volume_band::NAME,
    draft_sections::NAME,
];

pub fn is_known(kind: &str) -> bool {
    NAMES.contains(&kind)
}

pub fn is_port(kind: &str) -> bool {
    kind == port::NAME
}

pub fn compile_node(graph_id: &str, node: &NodeDef) -> Result<(), GraphError> {
    match node.kind.as_str() {
        port::NAME => port::compile(graph_id, node),
        kind if is_known(kind) => Ok(()),
        other => Err(GraphError::Invalid(format!(
            "graph `{graph_id}` node `{}` has unknown kind `{other}`",
            node.id
        ))),
    }
}

pub async fn execute(
    node: &NodeDef,
    binding: &OverlayBinding,
    state: &mut Map<String, Value>,
    ports: &dyn PortHost,
) -> Result<(), RunError> {
    match node.kind.as_str() {
        noop::NAME => {
            noop::execute();
            Ok(())
        }
        assign::NAME => {
            assign::execute(node, state);
            Ok(())
        }
        port::NAME => port::execute(node, binding, state, ports).await,
        ingest::NAME => ingest::execute(state),
        volume_band::NAME => {
            volume_band::execute(state);
            Ok(())
        }
        draft_sections::NAME => {
            draft_sections::execute(state);
            Ok(())
        }
        other => Err(RunError::Failed(format!(
            "node `{}` has unknown kind `{other}`",
            node.id
        ))),
    }
}
