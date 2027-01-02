//! Canonical G1 graph and `agents-http` override bindings.
//!
//! Gateway boot does not write these records. An operator PUTs them after
//! `agents-http` is connected.

use crate::types::{EdgeDef, GraphDef, NodeDef, OverlayBinding, OverlayMode, PortTarget, DONE};
use std::collections::BTreeMap;

pub const G1_ID: &str = "g1";
pub const G1_AGENT: &str = "agents-http";

pub fn graph() -> GraphDef {
    GraphDef {
        id: G1_ID.into(),
        entry: "ingest".into(),
        max_steps: 16,
        nodes: vec![
            node("ingest", "ingest"),
            node("band", "volume_band"),
            NodeDef {
                id: "templates".into(),
                kind: "port".into(),
                port: Some("native_draft".into()),
                set: Default::default(),
            },
            node("sections", "draft_sections"),
        ],
        edges: vec![
            edge("ingest", "band"),
            edge("band", "templates"),
            edge("templates", "sections"),
            edge("sections", DONE),
        ],
    }
}

pub fn draft_binding() -> OverlayBinding {
    binding("contract.draft")
}

pub fn dpa_binding() -> OverlayBinding {
    binding("contract.dpa")
}

fn binding(skill: &str) -> OverlayBinding {
    let mut ports = BTreeMap::new();
    ports.insert(
        "native_draft".into(),
        PortTarget {
            agent: G1_AGENT.into(),
            skill: skill.into(),
            bypass_overlay: true,
        },
    );
    OverlayBinding {
        agent: G1_AGENT.into(),
        skill: skill.into(),
        graph: G1_ID.into(),
        mode: OverlayMode::Override,
        ports,
    }
}

fn node(id: &str, kind: &str) -> NodeDef {
    NodeDef {
        id: id.into(),
        kind: kind.into(),
        port: None,
        set: Default::default(),
    }
}

fn edge(from: &str, to: &str) -> EdgeDef {
    EdgeDef {
        from: from.into(),
        to: to.into(),
        when: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::CompiledCatalog;

    #[test]
    fn g1_compiles_with_both_bindings() {
        let catalog =
            CompiledCatalog::compile_all(vec![graph()], vec![draft_binding(), dpa_binding()])
                .unwrap();
        assert!(catalog.overlay(G1_AGENT, "contract.draft").is_some());
        assert!(catalog.overlay(G1_AGENT, "contract.dpa").is_some());
    }
}
