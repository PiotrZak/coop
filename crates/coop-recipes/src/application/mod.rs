//! Application layer — sequence resolution, briefing, and static catalog.

pub mod briefing;
pub mod catalog;
pub mod resolver;

pub use briefing::{BriefingEngine, BriefingRules};
pub use catalog::StaticCatalog;
pub use resolver::{parse_hops, SequenceResolver};
