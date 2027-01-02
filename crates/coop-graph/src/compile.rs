//! Validate a graph definition and freeze it for the runner.

use crate::kinds;
use crate::types::{EdgeDef, GraphDef, GraphError, NodeDef, OverlayBinding, DONE};
use std::collections::{HashMap, HashSet};

/// Compile-time ceiling for `max_steps`. Larger values are rejected.
pub const COMPILE_MAX_STEPS: u32 = 64;

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledGraph {
    def: GraphDef,
    nodes: HashMap<String, NodeDef>,
    outgoing: HashMap<String, Vec<EdgeDef>>,
}

impl CompiledGraph {
    pub fn id(&self) -> &str {
        &self.def.id
    }

    pub fn definition(&self) -> &GraphDef {
        &self.def
    }

    pub fn entry(&self) -> &str {
        &self.def.entry
    }

    pub fn max_steps(&self) -> u32 {
        self.def.max_steps
    }

    pub fn node(&self, id: &str) -> Option<&NodeDef> {
        self.nodes.get(id)
    }

    pub fn edges_from(&self, id: &str) -> &[EdgeDef] {
        self.outgoing.get(id).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn ports(&self) -> Vec<String> {
        let mut ports: Vec<String> = self
            .nodes
            .values()
            .filter(|n| kinds::is_port(&n.kind))
            .filter_map(|n| n.port.clone())
            .collect();
        ports.sort();
        ports.dedup();
        ports
    }
}

pub fn compile(def: GraphDef) -> Result<CompiledGraph, GraphError> {
    let def = normalize(def)?;
    if def.max_steps == 0 || def.max_steps > COMPILE_MAX_STEPS {
        return Err(invalid(format!(
            "graph `{}` max_steps must be 1..={COMPILE_MAX_STEPS}",
            def.id
        )));
    }
    if def.nodes.is_empty() {
        return Err(invalid(format!("graph `{}` has no nodes", def.id)));
    }

    let mut nodes = HashMap::new();
    for node in &def.nodes {
        if node.id == DONE {
            return Err(invalid(format!(
                "graph `{}` cannot use `{DONE}` as a node id",
                def.id
            )));
        }
        if !kinds::is_known(&node.kind) {
            return Err(invalid(format!(
                "graph `{}` node `{}` has unknown kind `{}`",
                def.id, node.id, node.kind
            )));
        }
        kinds::compile_node(&def.id, node)?;
        if nodes.insert(node.id.clone(), node.clone()).is_some() {
            return Err(invalid(format!(
                "graph `{}` has duplicate node `{}`",
                def.id, node.id
            )));
        }
    }

    if !nodes.contains_key(&def.entry) {
        return Err(invalid(format!(
            "graph `{}` entry `{}` is not a node",
            def.id, def.entry
        )));
    }

    let mut outgoing: HashMap<String, Vec<EdgeDef>> = HashMap::new();
    for edge in &def.edges {
        if !nodes.contains_key(&edge.from) {
            return Err(invalid(format!(
                "graph `{}` edge from unknown node `{}`",
                def.id, edge.from
            )));
        }
        if edge.to != DONE && !nodes.contains_key(&edge.to) {
            return Err(invalid(format!(
                "graph `{}` edge to unknown node `{}`",
                def.id, edge.to
            )));
        }
        outgoing
            .entry(edge.from.clone())
            .or_default()
            .push(edge.clone());
    }

    for (from, edges) in &outgoing {
        validate_outgoing(&def.id, from, edges)?;
    }

    Ok(CompiledGraph {
        def,
        nodes,
        outgoing,
    })
}

pub fn compile_binding(
    binding: &OverlayBinding,
    graphs: &HashMap<String, CompiledGraph>,
) -> Result<(), GraphError> {
    if binding.agent.trim().is_empty()
        || binding.skill.trim().is_empty()
        || binding.graph.trim().is_empty()
    {
        return Err(invalid("overlay binding requires agent, skill, and graph"));
    }
    let Some(graph) = graphs.get(binding.graph.trim()) else {
        return Err(invalid(format!(
            "overlay `{}` + `{}` references unknown graph `{}`",
            binding.agent, binding.skill, binding.graph
        )));
    };
    for port in graph.ports() {
        let Some(target) = binding.ports.get(&port) else {
            return Err(invalid(format!(
                "overlay `{}` + `{}` is missing port `{port}`",
                binding.agent, binding.skill
            )));
        };
        if target.agent.trim().is_empty() || target.skill.trim().is_empty() {
            return Err(invalid(format!(
                "overlay `{}` + `{}` port `{port}` requires agent and skill",
                binding.agent, binding.skill
            )));
        }
    }
    Ok(())
}

fn normalize(mut def: GraphDef) -> Result<GraphDef, GraphError> {
    def.id = trim_required(&def.id, "graph id")?;
    def.entry = trim_required(&def.entry, "graph entry")?;
    for node in &mut def.nodes {
        node.id = trim_required(&node.id, "node id")?;
        node.kind = trim_required(&node.kind, "node kind")?;
        if let Some(port) = &mut node.port {
            *port = port.trim().to_string();
        }
    }
    for edge in &mut def.edges {
        edge.from = trim_required(&edge.from, "edge from")?;
        edge.to = trim_required(&edge.to, "edge to")?;
        if let Some(when) = &mut edge.when {
            *when = when.trim().to_string();
            if when.is_empty() {
                edge.when = None;
            }
        }
    }
    Ok(def)
}

fn validate_outgoing(graph_id: &str, from: &str, edges: &[EdgeDef]) -> Result<(), GraphError> {
    let unconditional = edges.iter().filter(|e| e.when.is_none()).count();
    if unconditional > 1 {
        return Err(invalid(format!(
            "graph `{graph_id}` node `{from}` has more than one unconditional edge"
        )));
    }
    if unconditional == 1 && edges.len() > 1 {
        return Err(invalid(format!(
            "graph `{graph_id}` node `{from}` mixes conditional and unconditional edges"
        )));
    }
    let mut seen = HashSet::new();
    for when in edges.iter().filter_map(|e| e.when.as_deref()) {
        if !seen.insert(when) {
            return Err(invalid(format!(
                "graph `{graph_id}` node `{from}` has duplicate edge condition `{when}`"
            )));
        }
    }
    Ok(())
}

fn trim_required(value: &str, what: &str) -> Result<String, GraphError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        Err(invalid(format!("{what} is required")))
    } else {
        Ok(trimmed.to_string())
    }
}

fn invalid(message: impl Into<String>) -> GraphError {
    GraphError::Invalid(message.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{EdgeDef, NodeDef};

    fn node(id: &str, kind: &str) -> NodeDef {
        NodeDef {
            id: id.into(),
            kind: kind.into(),
            port: None,
            set: Default::default(),
        }
    }

    fn linear() -> GraphDef {
        GraphDef {
            id: "g.linear".into(),
            entry: "a".into(),
            max_steps: 8,
            nodes: vec![node("a", "noop"), node("b", "noop")],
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
        }
    }

    #[test]
    fn compiles_linear_graph() {
        let compiled = compile(linear()).unwrap();
        assert_eq!(compiled.entry(), "a");
        assert_eq!(compiled.edges_from("a").len(), 1);
    }

    #[test]
    fn rejects_missing_entry() {
        let mut def = linear();
        def.entry = "missing".into();
        let err = compile(def).unwrap_err().to_string();
        assert!(err.contains("entry"), "{err}");
    }

    #[test]
    fn rejects_unknown_kind() {
        let mut def = linear();
        def.nodes[0].kind = "llm".into();
        let err = compile(def).unwrap_err().to_string();
        assert!(err.contains("unknown kind"), "{err}");
    }

    #[test]
    fn rejects_port_without_name() {
        let mut def = linear();
        def.nodes[0].kind = "port".into();
        let err = compile(def).unwrap_err().to_string();
        assert!(err.contains("missing `port`"), "{err}");
    }

    #[test]
    fn rejects_oversized_max_steps() {
        let mut def = linear();
        def.max_steps = COMPILE_MAX_STEPS + 1;
        let err = compile(def).unwrap_err().to_string();
        assert!(err.contains("max_steps"), "{err}");
    }

    #[test]
    fn trims_ids_before_compile() {
        let mut def = linear();
        def.id = " g.linear ".into();
        def.entry = " a ".into();
        def.nodes[0].id = " a ".into();
        let compiled = compile(def).unwrap();
        assert_eq!(compiled.id(), "g.linear");
        assert_eq!(compiled.entry(), "a");
    }
}
