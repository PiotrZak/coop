//! Infrastructure layer — concrete adapters for MCP envelopes and reference data.

pub mod mcp_payload;
pub mod reference_data;

pub use mcp_payload::{
    classify_payload, extract_data_items, hop_is_error, hops_summary_json, item_arg_value,
    item_arg_value_with_aliases, mcp_tool_payload, search_result_empty, tenant_from_data,
    McpPayloadClassifier, McpPayloadExtractor,
};
pub use reference_data::{
    SuffixNameNormalizer, TableCountryResolver, DEFAULT_COUNTRIES, DEFAULT_LEGAL_SUFFIXES,
};
