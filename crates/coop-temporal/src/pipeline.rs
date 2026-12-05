//! ContractPipeline result builders + stage payload helpers (workflow domain).

use serde_json::{json, Value};

use crate::types::{
    ContractPipelineInput, ContractPipelineResult, GateDecision, HopResult, PipelineStatus,
};

pub fn stage_data(input: &ContractPipelineInput) -> Value {
    let mut data = input.data.clone();
    if !data.is_object() {
        data = json!({});
    }
    if let Some(obj) = data.as_object_mut() {
        if let Some(cid) = &input.contract_id {
            obj.insert("contractId".into(), json!(cid));
        }
        if let Some(tid) = &input.tenant_id {
            obj.insert("tenantId".into(), json!(tid));
        }
        obj.insert("fleetId".into(), json!(&input.fleet_id));
    }
    data
}

pub fn draft_result(
    input: &ContractPipelineInput,
    status: PipelineStatus,
    hops: Vec<HopResult>,
    gate: Option<GateDecision>,
    next: Option<String>,
) -> ContractPipelineResult {
    ContractPipelineResult {
        workflow_id: input.workflow_id(),
        fleet_id: input.fleet_id.clone(),
        run_key: input.run_key.clone(),
        stage: "draft".into(),
        status,
        hops,
        gate,
        next,
    }
}
