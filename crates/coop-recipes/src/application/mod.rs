//! Application layer — workflow-agnostic use cases over domain ports.

pub mod briefing;
pub mod catalog;
pub mod resolver;

pub use briefing::{BriefingEngine, BriefingRules};
pub use catalog::{CompositeCatalog, DynamicCatalog, StaticCatalog};
pub use resolver::{parse_hops, SequenceResolver};
