//! In-hop skill overlay runner.
//!
//! Graphs and overlay bindings are data. Node kinds are compiled tools in
//! `kinds`. This crate compiles a definition and runs one hop. Hub AuthZ and
//! Temporal waits stay outside.

mod catalog;
mod compile;
pub mod g1;
mod kinds;
mod run;
mod types;

pub use catalog::CompiledCatalog;
pub use compile::{compile, compile_binding, CompiledGraph, COMPILE_MAX_STEPS};
pub use run::{run, PortHost, RunError};
pub use types::{
    EdgeDef, GraphDef, GraphError, NodeDef, OverlayBinding, OverlayMode, PortTarget, DONE,
};
