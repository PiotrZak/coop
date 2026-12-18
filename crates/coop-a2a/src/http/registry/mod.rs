//! Registry presentation — Agent Card, fleets, connect (Registry BC).

mod card;
mod connect;
mod fleets;

pub use card::agent_card;
pub use connect::connect_agent;
pub use fleets::{
    create_fleet, delete_fleet_member, get_fleet, list_fleets, patch_fleet, put_fleet_member,
    CreateFleetBody, PatchFleetBody, UpsertMemberBody,
};
