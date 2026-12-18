//! Facade composing connectivity + domain stores.

use crate::agents::AgentStore;
use crate::audit::AuditStore;
use crate::auth::AuthStore;
use crate::connectivity::RedisConn;
use crate::fleets::FleetStore;
use crate::results::ResultStore;
use crate::runs::RunStore;

/// Top-level Redis handle. Prefer typed accessors for SRP call sites.
#[derive(Clone)]
pub struct CoopStore {
    conn: RedisConn,
    kek: Option<[u8; 32]>,
    result_ttl_secs: Option<u64>,
}

impl CoopStore {
    pub fn new(conn: RedisConn, kek: Option<[u8; 32]>) -> Self {
        Self {
            conn,
            kek,
            result_ttl_secs: None,
        }
    }

    pub fn with_result_ttl(mut self, ttl_secs: Option<u64>) -> Self {
        self.result_ttl_secs = ttl_secs;
        self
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

    pub fn results(&self) -> ResultStore {
        ResultStore::new(&self.conn, self.result_ttl_secs)
    }

    pub fn runs(&self) -> RunStore {
        RunStore::new(&self.conn)
    }

    pub fn audit(&self) -> AuditStore {
        AuditStore::new(&self.conn)
    }

    pub fn has_secrets_kek(&self) -> bool {
        self.kek.is_some()
    }
}
