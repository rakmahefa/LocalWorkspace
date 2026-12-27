//! LocalWorkspace's lossless file discovery and reading engine.
pub mod context;
pub mod engine;
pub mod error;
pub mod model;
pub mod mcp;

pub use engine::WorkspaceEngine;
pub use error::{EngineError, Result};
pub use model::*;
