//! Gateway HTTP handlers split by BC: Identity · Registry · Routing · Results.

mod health;
pub mod identity;
mod registry;
mod results;
mod routing;
mod scope_gate;

pub use health::{health, ready, ReadyState};
pub use identity::{
    create_principal, get_principal, mint_api_credential, patch_principal, revoke_api_credential,
    whoami, CreatePrincipalBody, MintApiKeyBody, PatchPrincipalBody,
};
pub use registry::{
    agent_card, connect_agent, create_fleet, delete_fleet_member, get_fleet, list_fleets,
    patch_fleet, put_fleet_member, CreateFleetBody, PatchFleetBody, UpsertMemberBody,
};
pub use results::{get_result, get_run};
pub use routing::a2a_rpc;

use crate::card::McpBinding;
use crate::hub::HubService;
use coop_domain::Fleet;
use coop_identity::IdentityAuth;
use coop_store::CoopStore;
use std::sync::{Arc, RwLock};

#[derive(Clone)]
pub struct AppState {
    pub public_url: String,
    pub hub: HubService,
    pub auth: Arc<IdentityAuth>,
    pub fleets: Arc<RwLock<Vec<Fleet>>>,
    pub mcp: Arc<RwLock<Vec<McpBinding>>>,
    pub store: Option<Arc<CoopStore>>,
    pub connect_lock: Arc<tokio::sync::Mutex<()>>,
}
