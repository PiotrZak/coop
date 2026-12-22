//! Core domain layer — pure value objects, invariants, and workflow-agnostic ports.
//!
//! Zero coupling to procurement, external MCP JSON quirks, or country tables.

pub mod outcome;
pub mod ports;
pub mod schema;
pub mod sequence;

pub use outcome::{
    derive_run_state, quality_report, summarize_hops, HopQuality, HopStatus, QualityCounts,
    RunState,
};
pub use ports::{
    normalize_event, CountryResolver, NameNormalizer, PayloadClassifier, PayloadExtractor,
    RecipeCatalog,
};
pub use schema::{
    build_tool_args, build_tool_args_with_rules, ArgRules, FieldAliasRule, FieldRename, ToolSchema,
};
pub use sequence::{
    ForeachSpec, RecipeDefinition, RecipeMeta, RecipeSpec, ResolvedSequence, SequenceHop,
    FOREACH_CAP,
};
