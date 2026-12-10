//! Facade composing connectivity + domain stores (auth / agents / fleets).

use crate::agents::AgentStore;
use crate::auth::AuthStore;
use crate::connectivity::RedisConn;
use crate::fleets::FleetStore;

/// Top-level Redis handle. Prefer `auth()` / `agents()` / `fleets()` for SRP call sites.
#[derive(Clone)]
pub struct CoopStore {
    conn: RedisConn,
    kek: Option<[u8; 32]>,
}

impl CoopStore {
    pub fn new(conn: RedisConn, kek: Option<[u8; 32]>) -> Self {
        Self { conn, kek }
    }

    pub fn connectivity(&self) -> &RedisConn {
        &self.conn
    }

    pub fn auth(&self) -> AuthStore {
        AuthStore::new(&self.conn)
    }

    pub fn agents(&self) -> AgentStore {
        AgentStore::new(&self.conn, self.kek)
    }

    pub fn fleets(&self) -> FleetStore {
        FleetStore::new(&self.conn)
    }

    pub fn has_secrets_kek(&self) -> bool {
        self.kek.is_some()
    }
}
