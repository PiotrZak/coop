//! G1 `volume_band`: map record count / bytes onto Agents volume labels.

use super::fields::int_field;
use serde_json::{Map, Value};

pub const NAME: &str = "volume_band";

pub fn execute(state: &mut Map<String, Value>) {
    let records = int_field(state, "recordCount")
        .or_else(|| int_field(state, "record_count"))
        .unwrap_or(0);
    let bytes = int_field(state, "dataBytes")
        .or_else(|| int_field(state, "data_bytes"))
        .unwrap_or(0);
    let band = if records <= 0 && bytes <= 0 {
        "unknown"
    } else if records < 1_000 {
        "small"
    } else if records < 100_000 {
        "medium"
    } else if records < 1_000_000 {
        "large"
    } else {
        "xlarge"
    };
    state.insert("volumeBand".into(), Value::String(band.into()));
}
