//! In-memory compiled graphs and overlay bindings.

use crate::compile::{compile, compile_binding, CompiledGraph};
use crate::types::{GraphDef, GraphError, OverlayBinding};
use std::collections::HashMap;

#[derive(Debug, Clone, Default)]
pub struct CompiledCatalog {
    graphs: HashMap<String, CompiledGraph>,
    overlays: HashMap<String, OverlayBinding>,
}

impl CompiledCatalog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn compile_all(
        graphs: Vec<GraphDef>,
        overlays: Vec<OverlayBinding>,
    ) -> Result<Self, GraphError> {
        let mut compiled = HashMap::new();
        for def in graphs {
            let graph = compile(def)?;
            compiled.insert(graph.id().to_string(), graph);
        }
        let mut bound = HashMap::new();
        for overlay in overlays {
            compile_binding(&overlay, &compiled)?;
            bound.insert(overlay.key(), overlay);
        }
        Ok(Self {
            graphs: compiled,
            overlays: bound,
        })
    }

    pub fn graph(&self, id: &str) -> Option<&CompiledGraph> {
        self.graphs.get(id)
    }

    pub fn overlay(&self, agent: &str, skill: &str) -> Option<&OverlayBinding> {
        self.overlays.get(&format!("{agent}:{skill}"))
    }

    pub fn overlays(&self) -> impl Iterator<Item = &OverlayBinding> {
        self.overlays.values()
    }

    pub fn graph_count(&self) -> usize {
        self.graphs.len()
    }

    pub fn overlay_count(&self) -> usize {
        self.overlays.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{EdgeDef, NodeDef, OverlayMode, PortTarget, DONE};

    #[test]
    fn compiles_graph_and_binding() {
        let graph = GraphDef {
            id: "g1".into(),
            entry: "templates".into(),
            max_steps: 4,
            nodes: vec![NodeDef {
                id: "templates".into(),
                kind: "port".into(),
                port: Some("native_draft".into()),
                set: Default::default(),
            }],
            edges: vec![EdgeDef {
                from: "templates".into(),
                to: DONE.into(),
                when: None,
            }],
        };
        let overlay = OverlayBinding {
            agent: "agents-http".into(),
            skill: "contract.draft".into(),
            graph: "g1".into(),
            mode: OverlayMode::Override,
            ports: [(
                "native_draft".into(),
                PortTarget {
                    agent: "agents-http".into(),
                    skill: "contract.draft".into(),
                    bypass_overlay: true,
                },
            )]
            .into_iter()
            .collect(),
        };
        let catalog = CompiledCatalog::compile_all(vec![graph], vec![overlay]).unwrap();
        assert_eq!(catalog.graph_count(), 1);
        assert!(catalog.overlay("agents-http", "contract.draft").is_some());
    }

    #[test]
    fn rejects_binding_with_missing_port() {
        let graph = GraphDef {
            id: "g1".into(),
            entry: "templates".into(),
            max_steps: 4,
            nodes: vec![NodeDef {
                id: "templates".into(),
                kind: "port".into(),
                port: Some("native_draft".into()),
                set: Default::default(),
            }],
            edges: vec![],
        };
        let overlay = OverlayBinding {
            agent: "agents-http".into(),
            skill: "contract.draft".into(),
            graph: "g1".into(),
            mode: OverlayMode::Fill,
            ports: Default::default(),
        };
        let err = CompiledCatalog::compile_all(vec![graph], vec![overlay])
            .unwrap_err()
            .to_string();
        assert!(err.contains("missing port"), "{err}");
    }
}
