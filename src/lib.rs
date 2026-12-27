//! LocalWorkspace's lossless file discovery and reading engine.
pub mod engine;
pub mod error;
pub mod model;

pub use engine::WorkspaceEngine;
pub use error::{EngineError, Result};
pub use model::*;
