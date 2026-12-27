# LocalWorkspace

[![Rust CI](https://github.com/rakmahefa/LocalWorkspace/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/rakmahefa/LocalWorkspace/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

**LocalWorkspace is a read-only, local-first MCP server that gives AI assistants bounded, structured access to files in an explicitly selected workspace.** It is written in Rust and designed to preserve source bytes, make truncation visible, and keep file access constrained to the configured root.

## Why LocalWorkspace?

AI assistants often need source context spread across many files. Dumping entire files or directories into a conversation is wasteful and can lose important details. LocalWorkspace provides focused discovery, exact reads, batch reads, text search, and ranked context excerpts through the [Model Context Protocol (MCP)](https://modelcontextprotocol.io/).

The server is deliberately read-only: it does not create, edit, rename, or delete workspace files.

## Capabilities

The MCP server exposes these tools:

| Tool | Purpose |
| --- | --- |
| `workspace_info` | Describe the configured root, capabilities, and active limits. |
| `list_files` | List files and directories with entry type, size, and truncation status. |
| `read_bytes` | Read an exact byte range; return base64 bytes and UTF-8 text when valid. |
| `read_lines` | Read a one-based line window with byte offsets and an explicit byte budget. |
| `read_multiple_files` | Read several files under one shared byte budget; report per-file errors. |
| `search_text` | Search UTF-8 files with regular expressions and report skipped/oversized files. |
| `smart_context` | Find literal text or whole identifiers and return ranked, bounded excerpts. |

### Data and context guarantees

- **Bytes are authoritative.** Reads preserve the original bytes as base64. UTF-8 text is included only when decoding succeeds; invalid UTF-8 is reported rather than silently replaced.
- **Truncation is explicit.** Results include sizes, offsets, returned byte counts, and truncation/budget indicators where applicable.
- **Budgets are enforced.** The default per-read limit is 256 KiB. A single read is capped at 4 MiB; batch reads share a 4 MiB budget and accept at most 64 paths. Directory listings and search results are also bounded.
- **Search is transparent.** Regex search reports scanned, non-UTF-8, and oversized files. Smart context uses deterministic lexical relevance signals (including path/name relevance, match density, frequency, and case) rather than pretending to resolve semantic references.
- **No persistent index is required.** The initial engine traverses the workspace on demand; it does not require a database, vector store, or background indexing service.

## Requirements

- Rust **1.88+** to build from source.
- Linux or Windows for the currently tested CI targets.
- An existing directory to use as the workspace root.
- For the optional Cloudflare Quick Tunnel module only: the external `cloudflared` executable on `PATH`.

## Build and run

Clone the repository and build:

```sh
git clone https://github.com/rakmahefa/LocalWorkspace.git
cd LocalWorkspace
cargo test --all-targets
cargo build --release
```

Start the MCP server over stdio (the default transport):

```sh
./target/release/localworkspace --root /path/to/workspace
```

The server uses the current directory if `--root` is omitted. For MCP stdio clients, configure the executable and arguments in the client's MCP server configuration; standard output is reserved for protocol messages.

### Streamable HTTP

HTTP mode requires a random bearer token of at least 32 bytes. The token is read from `LOCALWORKSPACE_TOKEN`, not from command-line arguments or URL query parameters.

```sh
export LOCALWORKSPACE_TOKEN="$(openssl rand -hex 32)"
./target/release/localworkspace \
  --transport http \
  --root /path/to/workspace \
  --host 127.0.0.1 \
  --port 8765
```

- MCP endpoint: `/mcp` (requires `Authorization: Bearer <token>`).
- Liveness endpoint: `/health` (unauthenticated; returns `ok`).
- Default bind: `127.0.0.1:8765`. Keep the loopback default unless remote access is intentional.
- Optional `--max-read-bytes N` changes the configured per-read limit (default `262144` bytes; hard-capped by the engine at 4 MiB).

**Security:** HTTP mode rejects missing or incorrect bearer tokens and compares token bytes in constant time. Do not expose the service directly to an untrusted network. If remote access is required, use a trusted HTTPS ingress and retain application-level bearer authentication. A tunnel does not replace authentication.

## Optional Cloudflare Quick Tunnel module

The independent Rust library module `localworkspace::tunnel::CloudflareQuickTunnel` can start an external `cloudflared` Quick Tunnel for an already-running HTTP origin. It is not automatically started by the CLI and does not change MCP server startup.

```rust,no_run
use localworkspace::tunnel::CloudflareQuickTunnel;
use std::time::Duration;

let tunnel = CloudflareQuickTunnel::start(
    "http://127.0.0.1:8765",
    Duration::from_secs(30),
)?;
println!("Temporary public URL: {}", tunnel.public_url());
// The child process is stopped when the handle is dropped.
# Ok::<(), Box<dyn std::error::Error>>(())
```

Install `cloudflared` separately and ensure it is available on `PATH`. Quick Tunnel URLs are temporary and intended for development/testing, not production uptime. Keep `LOCALWORKSPACE_TOKEN` enabled when forwarding the HTTP service. For durable deployments, configure a named Cloudflare Tunnel and an appropriate Cloudflare Access policy.

See [the tunnel module notes](src/tunnel/README.md) for details.

## Configuration reference

| Argument | Default | Description |
| --- | --- | --- |
| `--root DIR` | Current directory | Workspace directory exposed to the server. |
| `--transport stdio\|http` | `stdio` | MCP transport. |
| `--host IP` | `127.0.0.1` | HTTP bind address; used in HTTP mode. |
| `--port N` | `8765` | HTTP port; used in HTTP mode. |
| `--max-read-bytes N` | `262144` | Configured per-read byte limit (maximum 4 MiB). |
| `--help`, `-h` | — | Print command-line help. |
| `--version`, `-V` | — | Print the application version. |

## Development and CI

Run the same core checks locally:

```sh
cargo fmt --all -- --check
cargo check --all-targets
cargo test --all-targets
```

GitHub Actions validates formatting, checks and tests on Linux and Windows, and checks the minimum supported Rust version. Release builds are produced for Linux x86_64 and Windows x86_64. Successful workflow artifacts are retained for 30 days. Pushing a version tag such as `v0.1.0` triggers a GitHub Release with the binaries and SHA-256 checksums.

macOS is not currently a CI target.

## Arch Linux

A native `PKGBUILD` is provided. From a checkout matching the release tag:

```sh
makepkg -si
```

Update `pkgver` in `PKGBUILD` when packaging a newer release. The package installs the executable, license, and documentation. Its install hooks do not remove user workspaces, credentials, configuration, or caches.

## Project layout

```text
src/
  context.rs          Ranked, bounded context retrieval
  engine.rs           Workspace traversal, reads, and search
  error.rs            Engine errors
  mcp.rs              MCP tools and authenticated HTTP transport
  model.rs            Structured result types
  tunnel/
    cloudflare.rs     Independent Cloudflare Quick Tunnel process wrapper
src/main.rs           CLI entry point
```

## Current scope and limitations

- Access is read-only; there are no file mutation tools.
- Smart context is lexical and deterministic, not a semantic code graph or vector search.
- The Cloudflare module wraps the separately installed `cloudflared` executable; it does not embed the binary, configure an account, or start the MCP server.
- The project currently validates Linux and Windows in CI; macOS support is not claimed.
- The legacy Python implementation is not part of this Rust project.

## License

LocalWorkspace is distributed under the [MIT License](LICENSE).
