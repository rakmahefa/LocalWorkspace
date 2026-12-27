use crate::{WorkspaceEngine};
use rmcp::{
    handler::server::wrapper::Parameters,
    model::CallToolResult,
    schemars::JsonSchema,
    tool, tool_router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{path::PathBuf, sync::Arc};

#[derive(Clone)]
pub struct LocalWorkspaceServer {
    engine: Arc<WorkspaceEngine>,
}

impl LocalWorkspaceServer {
    pub fn new(root: PathBuf, max_read_bytes: u64) -> crate::Result<Self> {
        Ok(Self {
            engine: Arc::new(WorkspaceEngine::new(root, max_read_bytes)?),
        })
    }
}

fn structured<T: Serialize>(value: T) -> CallToolResult {
    match serde_json::to_value(value) {
        Ok(value) => CallToolResult::structured(value),
        Err(error) => CallToolResult::structured_error(json!({
            "error": "serialization_error",
            "message": error.to_string()
        })),
    }
}

fn tool_error(error: impl std::fmt::Display) -> CallToolResult {
    CallToolResult::structured_error(json!({
        "error": "workspace_operation_failed",
        "message": error.to_string()
    }))
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ListFilesArgs {
    /// Optional path relative to the configured workspace root.
    pub path: Option<String>,
    /// Maximum number of entries to return.
    pub max_entries: usize,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReadBytesArgs {
    /// File path relative to the configured workspace root.
    pub path: String,
    /// Zero-based byte offset.
    pub offset_bytes: u64,
    /// Requested byte count, capped by the server's configured limit.
    pub limit_bytes: Option<u64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SearchTextArgs {
    /// Regular expression to search for.
    pub pattern: String,
    /// Optional file or directory path relative to the workspace root.
    pub path: Option<String>,
    /// Enable case-insensitive matching.
    pub case_insensitive: bool,
    /// Maximum number of matches to return.
    pub max_matches: usize,
}


#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReadLinesArgs {
    /// File path relative to the configured workspace root.
    pub path: String,
    /// One-based first line to return.
    pub start_line: u64,
    /// Maximum number of lines to return.
    pub max_lines: usize,
    /// Optional byte budget for this read.
    pub max_bytes: Option<u64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReadMultipleArgs {
    /// File paths relative to the configured workspace root.
    pub paths: Vec<String>,
    /// Shared byte budget across all requested files.
    pub budget_bytes: u64,
}

#[tool_router(server_handler)]
impl LocalWorkspaceServer {
    #[tool(description = "Describe the configured workspace root and active read limits.")]
    fn workspace_info(&self) -> CallToolResult {
        structured(json!({
            "name": "LocalWorkspace",
            "root": self.engine.root(),
            "read_only": true,
            "limits": {
                "max_read_bytes": self.engine.max_read_bytes(),
                "max_search_file_bytes": self.engine.max_search_file_bytes(),
                "max_batch_bytes": 4 * 1024 * 1024,
                "max_batch_paths": 64,
                "max_list_entries": 20_000,
                "max_search_matches": 5_000
            },
            "capabilities": ["list_files", "read_bytes", "search_text"],
            "read_semantics": {
                "bytes_are_authoritative": true,
                "utf8_decoding": "optional_and_lossless",
                "truncation": "always_reported"
            }
        }))
    }

    #[tool(description = "List files and directories. Results include kind, size, and an explicit truncation flag.")]
    async fn list_files(
        &self,
        Parameters(args): Parameters<ListFilesArgs>,
    ) -> CallToolResult {
        let engine = Arc::clone(&self.engine);
        let path = args.path.map(PathBuf::from);
        match tokio::task::spawn_blocking(move || engine.list_files(path.as_deref(), args.max_entries)).await {
            Ok(Ok(result)) => structured(result),
            Ok(Err(error)) => tool_error(error),
            Err(error) => tool_error(error),
        }
    }

    #[tool(description = "Read an exact byte range. Returns raw bytes plus optional UTF-8 text; invalid UTF-8 is never replaced or discarded.")]
    async fn read_bytes(
        &self,
        Parameters(args): Parameters<ReadBytesArgs>,
    ) -> CallToolResult {
        let engine = Arc::clone(&self.engine);
        match tokio::task::spawn_blocking(move || {
            engine.read_bytes(&PathBuf::from(args.path), args.offset_bytes, args.limit_bytes)
        }).await {
            Ok(Ok(result)) => structured(result),
            Ok(Err(error)) => tool_error(error),
            Err(error) => tool_error(error),
        }
    }

    #[tool(description = "Search UTF-8 text with a regular expression. The structured result reports scanned, non-UTF-8 and oversized files.")]
    async fn search_text(
        &self,
        Parameters(args): Parameters<SearchTextArgs>,
    ) -> CallToolResult {
        let engine = Arc::clone(&self.engine);
        let path = args.path.map(PathBuf::from);
        match tokio::task::spawn_blocking(move || {
            engine.search_text(&args.pattern, path.as_deref(), args.case_insensitive, args.max_matches)
        }).await {
            Ok(Ok(result)) => structured(result),
            Ok(Err(error)) => tool_error(error),
            Err(error) => tool_error(error),
        }
    }

    #[tool(description = "Read a one-based line window with a strict byte budget. Each line includes exact bytes and explicit UTF-8 status.")]
    async fn read_lines(
        &self,
        Parameters(args): Parameters<ReadLinesArgs>,
    ) -> CallToolResult {
        let engine = Arc::clone(&self.engine);
        match tokio::task::spawn_blocking(move || {
            engine.read_lines(&PathBuf::from(args.path), args.start_line, args.max_lines, args.max_bytes)
        }).await {
            Ok(Ok(result)) => structured(result),
            Ok(Err(error)) => tool_error(error),
            Err(error) => tool_error(error),
        }
    }

    #[tool(description = "Read multiple files using one shared byte budget. Per-file failures and unprocessed paths are reported explicitly.")]
    async fn read_multiple_files(
        &self,
        Parameters(args): Parameters<ReadMultipleArgs>,
    ) -> CallToolResult {
        let engine = Arc::clone(&self.engine);
        let paths = args.paths.into_iter().map(PathBuf::from).collect::<Vec<_>>();
        match tokio::task::spawn_blocking(move || engine.read_multiple(&paths, args.budget_bytes)).await {
            Ok(result) => structured(result),
            Err(error) => tool_error(error),
        }
    }

}
