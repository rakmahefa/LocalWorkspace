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

The server supports MCP stdio and authenticated Streamable HTTP transports. The available tools are:

- `workspace_info`: configured root and read semantics.
- `list_files`: file entries with type, size and explicit truncation status.
- `read_bytes`: exact byte ranges with optional UTF-8 text and decode-error offsets.
- `read_lines`: streaming one-based line windows with a byte budget and per-line UTF-8 status. Scans files up to 64 MiB to report total lines; oversized lines are returned as bounded prefixes with a truncation flag.
- `read_multiple_files`: multiple files under a shared byte budget; per-file errors remain visible.
- `search_text`: regex matches and counts for scanned, non-UTF-8 and oversized files.
- `smart_context`: literal or whole-identifier search with bounded surrounding lines and a shared byte budget. Results are ranked deterministically using filename/path relevance, source-file type, match density, occurrence count and exact-case matches. Each excerpt reports its score and match statistics. Overlapping windows are merged; when the budget is tight, the matching line is retained before surrounding context. Candidate memory and output are bounded; no persistent index is created. Results remain lexical, not a semantic symbol graph.

## Build and run

Requires Rust 1.88 or newer.

```sh
cargo test
cargo build --release
cargo run -- --transport stdio --root /path/to/workspace
```

For a remote MCP client, use Streamable HTTP. Set a random secret of at least 32 bytes in
`LOCALWORKSPACE_TOKEN`; the token is read only from the environment, never from command-line
arguments or URL query parameters:

```sh
export LOCALWORKSPACE_TOKEN="$(openssl rand -hex 32)"
cargo run -- --transport http --root /path/to/workspace --host 127.0.0.1 --port 8765
```

The MCP endpoint is `/mcp`; `/health` is an unauthenticated liveness check. HTTP requests to
`/mcp` require `Authorization: Bearer <token>`. The default bind address is loopback. If you
expose it through a tunnel, keep the token secret and use HTTPS at the tunnel boundary.
Use `--max-read-bytes N` to adjust the per-read limit (default: 262144 bytes).

## Release artifacts

Every successful CI run builds optimized Linux x86_64 and Windows x86_64 binaries and publishes
them as downloadable workflow artifacts (retained for 30 days). Push a version tag such as
`v0.1.0` to run the same validation/build pipeline and automatically publish a GitHub Release
with both binaries, the README, MIT license and SHA-256 checksums.

## Arch Linux (pacman)

The repository includes a native Rust `PKGBUILD` and Pacman install hooks:

```sh
makepkg -si
```

The package builds from the matching `v${pkgver}` Git tag and installs
`/usr/bin/localworkspace`, the license and documentation. Update `pkgver` in `PKGBUILD`
when packaging a new release. The `pre_remove()` and `post_remove()` hooks are deliberately
non-destructive: they do not erase user workspaces, configuration, credentials or caches.
Pacman removes only files owned by the package.

## Roadmap

1. Core read engine: byte-accurate reads, bounded line windows, batch reads and regex search.
2. Smart context: bounded lexical search, deterministic relevance ranking and query-oriented context assembly.
3. MCP transports: stdio and authenticated Streamable HTTP.
4. Runtime hardening: multi-root configuration, authentication, audit events and read-only mode.
5. CI and packaging: Linux and Windows builds plus reproducible release artifacts.

The initial search strategy uses local traversal and regular expressions, with deterministic lexical ranking. An index/cache will be
considered only after benchmarks demonstrate a measurable benefit; it must be bounded,
disposable and rebuildable.
