# LocalWorkspace

LocalWorkspace is a local workspace service for AI assistants. It exposes explicitly authorized folders through structured tools, while keeping file access on the user's machine.

The repository is being rebuilt in Rust. The previous Python implementation is preserved under [old_reference/](old_reference/) for migration reference; it is not part of the new build.

## Design principles

- **Lossless reads:** bytes are the source of truth. UTF-8 decoding is optional and invalid sequences are reported with their byte offset; bytes are never silently replaced.
- **Explicit limits:** every bounded read reports its offset, total size, returned size and whether more bytes remain.
- **Structured results:** file entries, reads, matches and errors are typed data, not ad-hoc terminal strings.
- **Workspace confinement:** paths are canonicalized and checked against configured roots.
- **Efficient discovery:** traversal respects ignore rules and does not follow directory symlinks by default.
- **Small footprint:** no database or vector store is required for the initial engine.

## Current development status

The Rust core now provides bounded byte-range reads, optional UTF-8 decoding, file discovery honoring ignore rules, regex search with explicit counts for non-UTF-8 and oversized files, path confinement and structured results. An MCP stdio server exposes `workspace_info`, `list_files`, `read_bytes` and `search_text`.

## Build and test

Requires a stable Rust toolchain (Rust 1.85 or newer).

```sh
cargo test
cargo run -- --root /path/to/workspace
```

## Planned architecture

1. Core engine: safe discovery, byte-accurate reads, search and structured errors.
2. Smart context: line/range reads, multi-file reads, symbol/reference discovery and bounded context assembly.
3. MCP interface: structured tool schemas over stdio and Streamable HTTP.
4. Runtime hardening: configuration, authentication, audit events and read-only mode.
5. CI and packaging: Linux, Windows and macOS builds, reproducible release artifacts.

The initial search strategy is local traversal plus regex. An index/cache may be introduced only after benchmarks demonstrate a benefit; it must remain bounded, disposable and rebuildable.
