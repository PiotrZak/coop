//! Hub observability (Langfuse). Soft-fail; never blocks routing.

pub mod langfuse;

pub use langfuse::{observe_child, observe_root, observe_root_if, Langfuse, SpanAttrs, SpanSink};
