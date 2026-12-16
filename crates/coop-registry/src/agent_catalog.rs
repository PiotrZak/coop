//! Agent skill catalog — merge code defaults into persisted registry entries.
//!
//! Domain rule: Redis may lag behind `default_agent_routes()` after deploys.
//! Reconciliation adds missing catalog routes/skills; it never removes custom ones.

use crate::backend::{AgentBackendConfig, AgentBackendKind, SkillRoute};

/// Kinds that carry HTTP skill→route maps from a code catalog.
pub fn uses_http_route_catalog(kind: AgentBackendKind) -> bool {
    matches!(
        kind,
        AgentBackendKind::AgentsHttp | AgentBackendKind::MasHttp
    )
}

/// Merge missing catalog routes into `cfg`. Returns `true` when `cfg` changed.
///
/// Open for extension (new catalog skills); closed for modification of existing
/// custom routes that are not in the catalog.
pub fn reconcile_agent_routes(cfg: &mut AgentBackendConfig, catalog: &[SkillRoute]) -> bool {
    if !uses_http_route_catalog(cfg.kind) || catalog.is_empty() {
        return false;
    }

    let mut changed = false;
    for route in catalog {
        if cfg.route_for(&route.skill).is_none() {
            cfg.routes.push(route.clone());
            changed = true;
        }
        if !cfg.supports(&route.skill) {
            cfg.skills.push(route.skill.clone());
            changed = true;
        }
    }
    changed
}

/// Reconcile every AgentsHttp/MasHttp backend against `catalog`; return ids that changed.
pub fn reconcile_backends(
    backends: &mut [AgentBackendConfig],
    catalog: &[SkillRoute],
) -> Vec<String> {
    let mut updated = Vec::new();
    for cfg in backends.iter_mut() {
        if reconcile_agent_routes(cfg, catalog) {
            updated.push(cfg.id.clone());
        }
    }
    updated
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::AuthStyle;
    use crate::default_agent_routes;

    fn agents_http_stub(skills: Vec<&str>, routes: Vec<SkillRoute>) -> AgentBackendConfig {
        AgentBackendConfig {
            id: "agents-http".into(),
            kind: AgentBackendKind::AgentsHttp,
            base_url: "http://localhost:5002".into(),
            auth_secret: String::new(),
            auth_style: AuthStyle::BearerAndLindleHeader,
            health_path: "/health".into(),
            default_tenant_id: "demo-tenant".into(),
            skills: skills.into_iter().map(str::to_string).collect(),
            priority: 10,
            required: false,
            routes,
        }
    }

    #[test]
    fn adds_missing_prepilot_plan_without_dropping_custom() {
        let catalog = default_agent_routes();
        let custom = SkillRoute::new("custom.skill", "POST", "/agents/custom", false);
        let mut cfg = agents_http_stub(
            vec!["investigate.execute", "custom.skill"],
            vec![
                SkillRoute::new(
                    "investigate.execute",
                    "POST",
                    "/agents/investigate",
                    false,
                ),
                custom.clone(),
            ],
        );

        assert!(reconcile_agent_routes(&mut cfg, &catalog));
        assert!(cfg.supports("prepilot.plan"));
        assert!(cfg.route_for("prepilot.plan").is_some());
        assert!(cfg.supports("custom.skill"));
        assert_eq!(cfg.route_for("custom.skill"), Some(&custom));
        // Idempotent
        assert!(!reconcile_agent_routes(&mut cfg, &catalog));
    }

    #[test]
    fn skips_mcp_backends() {
        let catalog = default_agent_routes();
        let mut cfg = AgentBackendConfig {
            id: "mcp".into(),
            kind: AgentBackendKind::Mcp,
            base_url: "http://localhost:8080".into(),
            auth_secret: String::new(),
            auth_style: AuthStyle::McpSecret,
            health_path: "/mcp/".into(),
            default_tenant_id: "demo-tenant".into(),
            skills: vec!["task.read".into()],
            priority: 0,
            required: false,
            routes: vec![],
        };
        assert!(!reconcile_agent_routes(&mut cfg, &catalog));
        assert_eq!(cfg.skills, vec!["task.read".to_string()]);
    }
}
