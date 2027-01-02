//! Graph definition and overlay binding persistence.

use crate::keys;
use crate::store::CoopStore;
use anyhow::{bail, Context, Result};
use coop_graph::{compile, compile_binding, CompiledCatalog, GraphDef, OverlayBinding};
use redis::AsyncCommands;
use serde::de::DeserializeOwned;
use std::collections::HashMap;

impl CoopStore {
    pub async fn put_graph(&self, def: &GraphDef) -> Result<()> {
        let compiled = compile(def.clone()).map_err(|e| anyhow::anyhow!(e))?;
        let json = serde_json::to_string(compiled.definition())?;
        let mut conn = self.manager();
        redis::pipe()
            .set(keys::graph(compiled.id()), json)
            .sadd(keys::index_graphs(), compiled.id())
            .query_async::<()>(&mut conn)
            .await
            .context("put graph")?;
        Ok(())
    }

    pub async fn get_graph(&self, id: &str) -> Result<Option<GraphDef>> {
        self.get_json(&keys::graph(id)).await
    }

    pub async fn list_graphs(&self) -> Result<Vec<GraphDef>> {
        let ids = self.smembers(keys::index_graphs()).await?;
        let redis_keys: Vec<String> = ids.iter().map(|id| keys::graph(id)).collect();
        self.get_json_required(&redis_keys, "graph").await
    }

    pub async fn delete_graph(&self, id: &str) -> Result<()> {
        if self.list_overlays().await?.iter().any(|o| o.graph == id) {
            bail!("graph `{id}` is still bound by an overlay");
        }
        let mut conn = self.manager();
        redis::pipe()
            .del(keys::graph(id))
            .srem(keys::index_graphs(), id)
            .query_async::<()>(&mut conn)
            .await
            .context("delete graph")?;
        Ok(())
    }

    pub async fn put_overlay(&self, binding: &OverlayBinding) -> Result<()> {
        let mut binding = binding.clone();
        binding.agent = binding.agent.trim().to_string();
        binding.skill = binding.skill.trim().to_string();
        binding.graph = binding.graph.trim().to_string();
        for target in binding.ports.values_mut() {
            target.agent = target.agent.trim().to_string();
            target.skill = target.skill.trim().to_string();
        }
        let Some(def) = self.get_graph(&binding.graph).await? else {
            bail!(
                "overlay `{}` + `{}` references unknown graph `{}`",
                binding.agent,
                binding.skill,
                binding.graph
            );
        };
        let compiled = compile(def).map_err(|e| anyhow::anyhow!(e))?;
        let graphs = HashMap::from([(compiled.id().to_string(), compiled)]);
        compile_binding(&binding, &graphs).map_err(|e| anyhow::anyhow!(e))?;

        let overlay_key = keys::overlay(&binding.agent, &binding.skill);
        let json = serde_json::to_string(&binding)?;
        let mut conn = self.manager();
        redis::pipe()
            .set(&overlay_key, json)
            .sadd(keys::index_overlays(), &overlay_key)
            .sadd(keys::agent_overlays(&binding.agent), &binding.skill)
            .query_async::<()>(&mut conn)
            .await
            .context("put overlay")?;
        Ok(())
    }

    pub async fn get_overlay(&self, agent_id: &str, skill: &str) -> Result<Option<OverlayBinding>> {
        self.get_json(&keys::overlay(agent_id, skill)).await
    }

    pub async fn list_overlays(&self) -> Result<Vec<OverlayBinding>> {
        let overlay_keys = self.smembers(keys::index_overlays()).await?;
        self.get_json_required(&overlay_keys, "overlay").await
    }

    pub async fn list_agent_overlays(&self, agent_id: &str) -> Result<Vec<OverlayBinding>> {
        let skills = self.smembers(&keys::agent_overlays(agent_id)).await?;
        let overlay_keys: Vec<String> = skills
            .iter()
            .map(|skill| keys::overlay(agent_id, skill))
            .collect();
        self.get_json_required(&overlay_keys, "overlay").await
    }

    pub async fn delete_overlay(&self, agent_id: &str, skill: &str) -> Result<()> {
        let overlay_key = keys::overlay(agent_id, skill);
        let mut conn = self.manager();
        redis::pipe()
            .del(&overlay_key)
            .srem(keys::index_overlays(), &overlay_key)
            .srem(keys::agent_overlays(agent_id), skill)
            .query_async::<()>(&mut conn)
            .await
            .context("delete overlay")?;
        Ok(())
    }

    pub async fn load_compiled_catalog(&self) -> Result<CompiledCatalog> {
        CompiledCatalog::compile_all(self.list_graphs().await?, self.list_overlays().await?)
            .map_err(|e| anyhow::anyhow!(e))
    }

    async fn smembers(&self, key: &str) -> Result<Vec<String>> {
        let mut conn = self.manager();
        conn.smembers(key)
            .await
            .with_context(|| format!("smembers {key}"))
    }

    async fn get_json<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let mut conn = self.manager();
        let json: Option<String> = conn.get(key).await?;
        json.map(|raw| serde_json::from_str(&raw).with_context(|| format!("decode {key}")))
            .transpose()
    }

    async fn get_json_required<T: DeserializeOwned>(
        &self,
        keys: &[String],
        kind: &str,
    ) -> Result<Vec<T>> {
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        let mut conn = self.manager();
        let mut pipe = redis::pipe();
        for key in keys {
            pipe.get(key);
        }
        let raws: Vec<Option<String>> = pipe
            .query_async(&mut conn)
            .await
            .with_context(|| format!("list {kind}s"))?;
        let mut out = Vec::with_capacity(keys.len());
        for (key, raw) in keys.iter().zip(raws) {
            let Some(raw) = raw else {
                bail!("{kind} index points at missing key `{key}`");
            };
            out.push(serde_json::from_str(&raw).with_context(|| format!("decode {key}"))?);
        }
        Ok(out)
    }
}
