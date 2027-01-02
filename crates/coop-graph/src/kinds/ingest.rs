//! G1 `ingest`: alias hop fields and require `contractId`.

use super::fields::{copy_alias, string_field};
use crate::run::RunError;
use serde_json::{Map, Value};

pub const NAME: &str = "ingest";

pub fn execute(state: &mut Map<String, Value>) -> Result<(), RunError> {
    copy_alias(state, "contract_id", "contractId");
    copy_alias(state, "tenant_id", "tenantId");
    copy_alias(state, "record_count", "recordCount");
    copy_alias(state, "data_bytes", "dataBytes");
    let Some(id) = string_field(state, "contractId").filter(|s| !s.is_empty()) else {
        return Err(RunError::Invalid(
            "G1 requires contractId on the hop payload".into(),
        ));
    };
    state.insert("contractId".into(), Value::String(id));
    Ok(())
}
