//! Default HTTP skill→route catalogs, separated by backend (`lindle`, `mas`).

mod lindle;
mod mas;

use crate::backend::SkillRoute;

pub use lindle::default_agent_routes;
pub use mas::mas_routes;

pub(super) fn get(path: &str, skills: &[&str]) -> Vec<SkillRoute> {
    map_routes("GET", path, false, skills)
}

pub(super) fn post(path: &str, skills: &[&str]) -> Vec<SkillRoute> {
    map_routes("POST", path, false, skills)
}

/// MAS FastAPI: POST with Query params and empty body.
pub(super) fn post_query(path: &str, skills: &[&str]) -> Vec<SkillRoute> {
    map_routes("POST", path, true, skills)
}

fn map_routes(method: &str, path: &str, query_only: bool, skills: &[&str]) -> Vec<SkillRoute> {
    skills
        .iter()
        .map(|skill| SkillRoute::new(*skill, method, path, query_only))
        .collect()
}
