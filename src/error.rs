use std::path::PathBuf;

pub type Result<T> = std::result::Result<T, EngineError>;

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("path is outside the configured workspace: {0}")]
    OutsideWorkspace(PathBuf),
    #[error("path does not exist: {0}")]
    NotFound(PathBuf),
    #[error("not a regular file: {0}")]
    NotAFile(PathBuf),
    #[error("not a directory: {0}")]
    NotADirectory(PathBuf),
    #[error("file exceeds the configured read limit ({size} bytes > {limit} bytes)")]
    TooLarge { size: u64, limit: u64 },
    #[error("file is not valid UTF-8 at byte offset {valid_up_to}")]
    InvalidUtf8 { valid_up_to: usize },
    #[error("invalid regular expression: {0}")]
    InvalidPattern(String),
    #[error("workspace capability is disabled: {0}")]
    PermissionDenied(&'static str),
    #[error("invalid workspace-relative path: {0}")]
    InvalidWorkspacePath(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}
