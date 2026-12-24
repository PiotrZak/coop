//! Core domain layer — pure value objects and invariants.

pub mod outcome;
pub mod schema;
pub mod sequence;

pub use outcome::{
    derive_run_state, quality_report, summarize_hops, HopQuality, HopStatus, QualityCounts,
    RunState,
};
pub use schema::{
    build_tool_args, build_tool_args_with_rules, ArgRules, FieldAliasRule, FieldRename, ToolSchema,
};
pub use sequence::{
    normalize_event, ForeachSpec, RecipeDefinition, RecipeMeta, RecipeSpec, ResolvedSequence,
    SequenceHop, FOREACH_CAP,
};
