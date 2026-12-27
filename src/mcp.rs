use crate::{Capability, WorkspaceEngine, WorkspacePolicy, WorkspaceMetadata};
use axum::{
    body::Body,
    extract::{Request, State},
    http::{header::AUTHORIZATION, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService,
    session::local::LocalSessionManager,
};
use subtle::ConstantTimeEq;
use rmcp::{
    handler::server::wrapper::Parameters,
    model::CallToolResult,
    schemars::JsonSchema,
    tool, tool_router,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{path::PathBuf, sync::Arc};

#[derive(Clone)]
pub struct LocalWorkspaceServer {
    engine: Arc<WorkspaceEngine>,
}

impl LocalWorkspaceServer {
    pub fn new(root: PathBuf, max_read_bytes: u64) -> crate::Result<Self> {
        Self::with_policy(root, max_read_bytes, WorkspacePolicy::read_only())
    }

    pub fn with_policy(root: PathBuf, max_read_bytes: u64, policy: WorkspacePolicy) -> crate::Result<Self> {
        Ok(Self { engine: Arc::new(WorkspaceEngine::with_policy(root, max_read_bytes, policy)?) })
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
pub struct InspectPathArgs {
    /// Existing path relative to the configured workspace root.
    pub path: String,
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

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SmartContextArgs {
    /// Literal text or identifier to find (not a regular expression).
    pub query: String,
    /// Optional file or directory relative to the workspace root.
    pub path: Option<String>,
    /// Match whole identifiers using word boundaries.
    pub whole_word: bool,
    /// Enable case-insensitive matching.
    pub case_insensitive: bool,
    /// Lines of context on each side of a match (capped at 10).
    pub context_lines: usize,
    /// Maximum total source bytes in returned excerpts.
    pub budget_bytes: u64,
    /// Maximum number of excerpts.
    pub max_excerpts: usize,
}

#[tool_router(server_handler)]
impl LocalWorkspaceServer {
    #[tool(description = "Describe the configured workspace root and active read limits.")]
    fn workspace_info(&self) -> CallToolResult {
        structured(json!({
            "name": "LocalWorkspace",
            "product": "full_local_workspace",
            "implementation_stage": "read_only_baseline",
            "root": self.engine.root(),
            "read_only": !self.engine.policy().write,
            "permissions": {
                "read": self.engine.policy().read,
                "write": self.engine.policy().write,
                "delete": self.engine.policy().delete,
                "execute": self.engine.policy().execute,
                "git": self.engine.policy().git,
                "remote_git": self.engine.policy().remote_git
            },
            "limits": {
                "max_read_bytes": self.engine.max_read_bytes(),
                "max_search_file_bytes": self.engine.max_search_file_bytes(),
                "max_batch_bytes": 4 * 1024 * 1024,
                "max_batch_paths": 64,
                "max_list_entries": 20_000,
                "max_search_matches": 5_000
            },
            "capabilities": ["workspace_info", "list_files", "inspect_path", "read_bytes", "read_lines", "read_multiple_files", "search_text", "smart_context"],
            "planned_capabilities": ["file_write", "file_edit", "file_patch", "directory_management", "copy_move", "recoverable_delete", "controlled_terminal", "process_management", "git", "resources", "prompts"],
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

    #[tool(description = "Inspect metadata for an existing workspace path without reading file contents.")]
    async fn inspect_path(&self, Parameters(args): Parameters<InspectPathArgs>) -> CallToolResult {
        let engine = Arc::clone(&self.engine);
        match tokio::task::spawn_blocking(move || engine.inspect_path(&PathBuf::from(args.path))).await {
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

    #[tool(description = "Find literal text or whole identifiers and return bounded nearby lines ranked by filename relevance, match density, frequency and exact-case matches. Each excerpt reports its relevance score and match statistics; results are lexical, not semantic references.")]
    async fn smart_context(
        &self,
        Parameters(args): Parameters<SmartContextArgs>,
    ) -> CallToolResult {
        let engine = Arc::clone(&self.engine);
        let path = args.path.map(PathBuf::from);
        match tokio::task::spawn_blocking(move || {
            engine.smart_context(&args.query, path.as_deref(), args.whole_word,
                args.case_insensitive, args.context_lines, args.budget_bytes, args.max_excerpts)
        }).await {
            Ok(Ok(result)) => structured(result),
            Ok(Err(error)) => tool_error(error),
            Err(error) => tool_error(error),
        }
    }
}

async fn require_bearer(
    State(expected): State<Arc<str>>,
    request: Request<Body>,
    next: Next,
) -> Response {
    let supplied = request.headers()
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    let authorized = supplied.is_some_and(|value| {
        value.len() == expected.len()
            && bool::from(value.as_bytes().ct_eq(expected.as_bytes()))
    });
    if !authorized {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    next.run(request).await
}

/// Serve the same tool handler over authenticated MCP Streamable HTTP.
pub async fn serve_http(
    server: LocalWorkspaceServer,
    host: std::net::IpAddr,
    port: u16,
    token: String,
) -> Result<(), Box<dyn std::error::Error>> {
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true);
    let service = StreamableHttpService::new(
        move || Ok(server.clone()),
        LocalSessionManager::default().into(),
        config,
    );
    let protected_mcp = Router::new()
        .route_service("/mcp", service)
        .route_layer(middleware::from_fn_with_state(Arc::<str>::from(token), require_bearer));
    let app = Router::new()
        .route("/health", get(|| async { "ok" }))
        .merge(protected_mcp);
    let listener = tokio::net::TcpListener::bind((host, port)).await?;
    eprintln!("LocalWorkspace MCP HTTP listening on http://{host}:{port}/mcp");
    axum::serve(listener, app).await?;
    Ok(())
}
