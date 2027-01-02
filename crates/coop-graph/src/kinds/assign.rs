//! `assign` merges the node `set` object into hop state.

use crate::types::NodeDef;
use serde_json::{Map, Value};

pub const NAME: &str = "assign";

pub fn execute(node: &NodeDef, state: &mut Map<String, Value>) {
    for (k, v) in &node.set {
        state.insert(k.clone(), v.clone());
    }
}
