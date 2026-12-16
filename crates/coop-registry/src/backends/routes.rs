//! Skill → HTTP route helpers.

use crate::backend::SkillRoute;

pub fn get(path: &str, skills: &[&str]) -> Vec<SkillRoute> {
    map("GET", path, false, skills)
}

pub fn post(path: &str, skills: &[&str]) -> Vec<SkillRoute> {
    map("POST", path, false, skills)
}

/// MAS FastAPI: POST with Query params and empty body.
pub fn post_query(path: &str, skills: &[&str]) -> Vec<SkillRoute> {
    map("POST", path, true, skills)
}

fn map(method: &str, path: &str, query_only: bool, skills: &[&str]) -> Vec<SkillRoute> {
    skills
        .iter()
        .map(|skill| SkillRoute::new(*skill, method, path, query_only))
        .collect()
}
