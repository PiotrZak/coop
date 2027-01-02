//! Execute a compiled graph against a hop state bag.

use crate::compile::CompiledGraph;
use crate::kinds;
use crate::types::{OverlayBinding, PortTarget};
use async_trait::async_trait;
use serde_json::{Map, Value};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RunError {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Failed(String),
}

impl RunError {
    pub fn is_invalid(&self) -> bool {
        matches!(self, Self::Invalid(_))
    }
}

/// Nested backend call used by `port` nodes.
#[async_trait]
pub trait PortHost: Send + Sync {
    async fn call_port(
        &self,
        port: &str,
        target: &PortTarget,
        state: &Map<String, Value>,
    ) -> Result<Value, RunError>;
}

pub async fn run(
    graph: &CompiledGraph,
    binding: &OverlayBinding,
    mut state: Map<String, Value>,
    ports: &dyn PortHost,
) -> Result<Map<String, Value>, RunError> {
    let mut current = graph.entry().to_string();
    let mut steps = 0u32;

    loop {
        if current == crate::DONE {
            return Ok(state);
        }
        steps += 1;
        if steps > graph.max_steps() {
            return Err(RunError::Failed(format!(
                "graph `{}` exceeded max_steps {}",
                graph.id(),
                graph.max_steps()
            )));
        }

        let node = graph.node(&current).ok_or_else(|| {
            RunError::Failed(format!(
                "graph `{}` lost node `{current}` during run",
                graph.id()
            ))
        })?;
        kinds::execute(node, binding, &mut state, ports).await?;
        current = next_node(graph, &current, &state)?;
    }
}

fn next_node(
    graph: &CompiledGraph,
    current: &str,
    state: &Map<String, Value>,
) -> Result<String, RunError> {
    let edges = graph.edges_from(current);
    if edges.is_empty() {
        return Ok(crate::DONE.into());
    }
    if let Some(edge) = edges.iter().find(|e| e.when.is_none()) {
        return Ok(edge.to.clone());
    }
    let status = state
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or_default();
    edges
        .iter()
        .find(|e| e.when.as_deref() == Some(status))
        .map(|e| e.to.clone())
        .ok_or_else(|| {
            RunError::Failed(format!(
                "graph `{}` node `{current}` has no edge for status `{status}`",
                graph.id()
            ))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compile::compile;
    use crate::types::{EdgeDef, GraphDef, NodeDef, OverlayMode, DONE};
    use serde_json::json;

    struct NoPorts;

    #[async_trait]
    impl PortHost for NoPorts {
        async fn call_port(
            &self,
            port: &str,
            _target: &PortTarget,
            _state: &Map<String, Value>,
        ) -> Result<Value, RunError> {
            Err(RunError::Failed(format!("unexpected port `{port}`")))
        }
    }

    struct EchoPort;

    #[async_trait]
    impl PortHost for EchoPort {
        async fn call_port(
            &self,
            port: &str,
            target: &PortTarget,
            _state: &Map<String, Value>,
        ) -> Result<Value, RunError> {
            Ok(json!({ "port": port, "skill": target.skill }))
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

    fn assign(id: &str, set: Value) -> NodeDef {
        NodeDef {
            id: id.into(),
            kind: "assign".into(),
            port: None,
            set: set.as_object().cloned().unwrap(),
        }
    }

    fn binding() -> OverlayBinding {
        OverlayBinding {
            agent: "agents-http".into(),
            skill: "contract.draft".into(),
            graph: "g.linear".into(),
            mode: OverlayMode::Fill,
            ports: Default::default(),
        }
    }

    #[tokio::test]
    async fn runs_linear_nodes() {
        let graph = compile(GraphDef {
            id: "g.linear".into(),
            entry: "a".into(),
            max_steps: 8,
            nodes: vec![
                assign("a", json!({"a": 1})),
                assign("b", json!({"b": true})),
            ],
            edges: vec![
                EdgeDef {
                    from: "a".into(),
                    to: "b".into(),
                    when: None,
                },
                EdgeDef {
                    from: "b".into(),
                    to: DONE.into(),
                    when: None,
                },
            ],
        })
        .unwrap();
        let out = run(&graph, &binding(), Map::new(), &NoPorts).await.unwrap();
        assert_eq!(out["a"], json!(1));
        assert_eq!(out["b"], json!(true));
    }

    #[tokio::test]
    async fn follows_conditional_edge() {
        let graph = compile(GraphDef {
            id: "g.branch".into(),
            entry: "check".into(),
            max_steps: 8,
            nodes: vec![
                assign("check", json!({"status": "needs_review"})),
                assign("review", json!({"reviewed": true})),
                node("ok", "noop"),
            ],
            edges: vec![
                EdgeDef {
                    from: "check".into(),
                    to: "review".into(),
                    when: Some("needs_review".into()),
                },
                EdgeDef {
                    from: "check".into(),
                    to: "ok".into(),
                    when: Some("ok".into()),
                },
                EdgeDef {
                    from: "review".into(),
                    to: DONE.into(),
                    when: None,
                },
                EdgeDef {
                    from: "ok".into(),
                    to: DONE.into(),
                    when: None,
                },
            ],
        })
        .unwrap();
        let out = run(&graph, &binding(), Map::new(), &NoPorts).await.unwrap();
        assert_eq!(out["reviewed"], json!(true));
        assert!(out.get("ok").is_none());
    }

    #[tokio::test]
    async fn stops_at_max_steps() {
        let graph = compile(GraphDef {
            id: "g.loop".into(),
            entry: "a".into(),
            max_steps: 3,
            nodes: vec![node("a", "noop")],
            edges: vec![EdgeDef {
                from: "a".into(),
                to: "a".into(),
                when: None,
            }],
        })
        .unwrap();
        let err = run(&graph, &binding(), Map::new(), &NoPorts)
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("max_steps"), "{err}");
    }

    #[tokio::test]
    async fn port_node_writes_host_result() {
        let graph = compile(GraphDef {
            id: "g.port".into(),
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
        })
        .unwrap();
        let mut overlay = binding();
        overlay.graph = "g.port".into();
        overlay.ports.insert(
            "native_draft".into(),
            PortTarget {
                agent: "agents-http".into(),
                skill: "contract.draft".into(),
                bypass_overlay: true,
            },
        );
        let out = run(&graph, &overlay, Map::new(), &EchoPort).await.unwrap();
        assert_eq!(out["native_draft"]["skill"], json!("contract.draft"));
    }

    struct TemplatePort;

    #[async_trait]
    impl PortHost for TemplatePort {
        async fn call_port(
            &self,
            _port: &str,
            target: &PortTarget,
            state: &Map<String, Value>,
        ) -> Result<Value, RunError> {
            Ok(json!({
                "contractId": state.get("contractId").cloned().unwrap_or(json!(null)),
                "skill": target.skill,
                "draftBody": "MSA template",
                "clauses": { "scope": "pilot" },
                "volumeBand": state.get("volumeBand").cloned().unwrap_or(json!(null)),
            }))
        }
    }

    #[tokio::test]
    async fn g1_builds_sections_from_native_template() {
        let graph = compile(crate::g1::graph()).unwrap();
        let mut state = Map::new();
        state.insert("contract_id".into(), json!("ctr-1"));
        state.insert("recordCount".into(), json!(50_000));
        let out = run(&graph, &crate::g1::draft_binding(), state, &TemplatePort)
            .await
            .unwrap();
        assert_eq!(out["contractId"], json!("ctr-1"));
        assert_eq!(out["volumeBand"], json!("medium"));
        assert_eq!(out["draftBody"], json!("MSA template"));
        assert_eq!(out["draft"]["sections"][0]["id"], json!("body"));
        assert_eq!(out["native_draft"]["skill"], json!("contract.draft"));
    }

    #[tokio::test]
    async fn g1_requires_contract_id() {
        let graph = compile(crate::g1::graph()).unwrap();
        let err = run(
            &graph,
            &crate::g1::draft_binding(),
            Map::new(),
            &TemplatePort,
        )
        .await
        .unwrap_err()
        .to_string();
        assert!(err.contains("contractId"), "{err}");
    }
}
