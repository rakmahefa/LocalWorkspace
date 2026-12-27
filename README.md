# LocalWorkspace

LocalWorkspace is a local workspace service for AI assistants. It exposes explicitly
authorized folders through structured MCP tools while keeping file access on the user's
machine.

The repository is being rebuilt in Rust. The previous Python implementation is preserved
under [old_reference/](old_reference/) as migration reference and is not part of the new build.

## Design principles

- **Lossless reads:** raw bytes are authoritative. UTF-8 decoding is optional; invalid byte
  sequences are reported with their offset and never silently replaced. Binary payloads are represented as base64 inside the structured result.
- **Explicit limits:** reads report byte offsets, total size, returned size and truncation.
- **Structured results:** tools return typed JSON objects, not ad-hoc text dumps.
- **Workspace confinement:** paths are canonicalized and checked against the configured root.
- **Bounded memory:** reads have byte budgets; search skips and reports files outside its size
  limit; multi-file reads share a total budget.
- **Small footprint:** no database or vector store is required for the initial engine.

## MCP tools

The current stdio server exposes:

- `workspace_info`: configured root and read semantics.
- `list_files`: file entries with type, size and explicit truncation status.
- `read_bytes`: exact byte ranges with optional UTF-8 text and decode-error offsets.
- `read_lines`: one-based line windows with a byte budget and per-line UTF-8 status.
- `read_multiple_files`: multiple files under a shared byte budget; per-file errors remain visible.
- `search_text`: regex matches and counts for scanned, non-UTF-8 and oversized files.

## Build and run

Requires Rust 1.88 or newer.

```sh
cargo test
cargo run -- --root /path/to/workspace
```

The process communicates over MCP stdio. Standard output is reserved for protocol messages.
Use `--max-read-bytes N` to adjust the per-read limit (default: 262144 bytes).

## Roadmap

1. Core read engine: byte-accurate reads, bounded line windows, batch reads and regex search.
2. Smart context: symbol/reference discovery and query-oriented context assembly.
3. MCP transports: stdio first, then Streamable HTTP.
4. Runtime hardening: multi-root configuration, authentication, audit events and read-only mode.
5. CI and packaging: Linux, Windows and macOS builds plus reproducible release artifacts.

The initial search strategy uses local traversal and regular expressions. An index/cache will be
considered only after benchmarks demonstrate a measurable benefit; it must be bounded,
disposable and rebuildable.
