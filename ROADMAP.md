# LocalWorkspace implementation roadmap

This document defines the target for LocalWorkspace as a complete local workspace controlled through MCP. A phase is complete only when its implementation, tests, documentation, and CI checks agree. Do not expose planned functionality as an available MCP capability.

## Product contract

LocalWorkspace is a local-first workspace runtime, not a read-only file browser. It is responsible for operating inside one explicitly configured root and exposing those operations through MCP. It does not implicitly grant arbitrary host access.

The existing 0.1.x code is the read-only foundation. The roadmap below describes work still to be delivered.

## Design decisions

The following defaults are adopted for implementation:

- **Permissions:** independently configurable capabilities for read, write, delete, terminal/process execution, and Git operations. A disabled capability must be rejected by the engine, not merely hidden from MCP discovery.
- **Terminal:** controlled execution, never an unrestricted shell by default. Commands run with an explicit working directory, timeout, output cap, and execution policy.
- **Deletion:** recoverable workspace trash by default. Permanent deletion is a distinct, explicitly enabled operation.
- **Git:** full Git workflow support is the target. Remote push/pull and destructive state-changing operations require a separate permission and explicit confirmation.
- **Network:** HTTP remains loopback-bound by default and authenticated. Cloudflare tunneling does not bypass MCP authentication or workspace permissions.
- **Compatibility:** preserve the current lossless byte-reading behavior and existing MCP tool names where practical.

## Security invariants

1. **Root confinement:** no operation may read or mutate outside the configured root.
2. **Symlink/reparse-point safety:** path traversal must not escape through symlinks or platform reparse points. Mutating operations must address TOCTOU races, not just perform a string-prefix check.
3. **Capability enforcement:** permissions are checked in the core workspace layer for every operation, regardless of transport.
4. **Safe writes:** write to a temporary file in the destination directory, flush/sync as appropriate, then atomically replace; never expose partially written content as success.
5. **Conflict detection:** edits may require an expected hash or content precondition. A stale precondition fails without changing the target.
6. **Recoverable destructive actions:** deletion moves content into managed trash by default and returns a restore identifier.
7. **Resource bounds:** enforce file-size, batch-count, traversal, command-time, process-count, and stdout/stderr limits.
8. **Auditability:** mutating and execution operations return structured outcomes and emit operation records without logging file contents, secrets, or credentials.
9. **Honest capability discovery:** `workspace_info` and MCP tool discovery reflect the actual effective permissions and implemented operations.

## Phases

### Phase 0 — Product contract and roadmap
- Correct the product description: full local workspace, MCP-native.
- Clearly distinguish the current read-only baseline from target capabilities.
- Publish the implementation phases and security invariants.
- Keep runtime capability metadata truthful.

**Definition of done:** README and MCP metadata identify the product direction and the current implemented stage without advertising future tools. CI passes.

### Phase 1 — Workspace core, path model, and permissions

**Implementation note:** the initial path abstraction rejects parent traversal, canonicalizes existing ancestors, and checks the canonical path against the root. Standard-library path checks do not eliminate TOCTOU races; mutation implementations must use handle-relative/no-follow primitives or equivalent platform-specific protections before claiming race-free confinement.
- Introduce a dedicated workspace root/path abstraction for existing and not-yet-existing destinations.
- Add explicit capability policy and configuration plumbing.
- Enforce root confinement and symlink/reparse-point protections for read and future mutation paths.
- Add metadata inspection and consistent typed errors.
- Add adversarial tests for traversal, symlinks, missing paths, path normalization, and permission denial.

**Definition of done:** all existing read tools use the shared path/policy layer; mutation APIs cannot be called without passing policy checks; Linux and Windows security tests pass.

### Phase 2 — File creation, writes, and editing
- Add create/write/replace operations with atomic writes.
- Add exact replacement, bounded range edits, and patch application with preconditions.
- Preserve arbitrary bytes; text-only operations must reject invalid UTF-8 rather than corrupt it.
- Return hashes, byte counts, and conflict details.
- Expose the operations through MCP only after core tests pass.

**Definition of done:** tests cover atomicity, existing-file conflicts, stale hashes, invalid UTF-8, size limits, and root confinement.

### Phase 3 — Directories, copy/move, and recoverable deletion
- Add directory creation, copy, rename/move, and delete-to-trash.
- Prevent overwrite by default unless the caller explicitly selects a conflict policy.
- Reject cycles, unsafe destination parents, symlink escapes, and cross-device assumptions that cannot be honored.
- Add restore and explicit permanent-delete operations under a separate permission.

**Definition of done:** operations are tested for files and directory trees, conflict cases, rollback on failure, and trash restoration.

### Phase 4 — Multi-path transactions and undo
- Add prevalidated multi-file operation batches.
- Define transaction boundaries and partial-failure semantics explicitly.
- Record operation manifests and support undo/restore for supported operation types.
- Never claim cross-filesystem or multi-file atomicity unless it is actually guaranteed.

**Definition of done:** failure-injection tests demonstrate documented outcomes and recovery behavior.

### Phase 5 — Controlled terminal and process management
- Add command execution behind a separate disabled-by-default capability.
- Use explicit command/argument vectors; do not concatenate untrusted strings into a shell command.
- Enforce working-directory confinement, environment policy, timeout, process lifecycle, output limits, and cancellation.
- Expose process handles and bounded stdout/stderr reads for long-running commands.

**Definition of done:** tests cover timeout, cancellation, output overflow, invalid working directories, permission denial, and child cleanup on Linux and Windows.

### Phase 6 — Git integration
- Add status, diff, log, branch, and repository inspection.
- Add stage, commit, checkout, fetch, pull, and push as separately permissioned actions.
- Require confirmation tokens/explicit confirmation for remote writes and destructive operations.
- Preserve credentials outside logs and tool results.

**Definition of done:** isolated temporary-repository integration tests cover local and remote-style workflows and verify sensitive-action gating.

### Phase 7 — Complete MCP surface
- Add useful MCP Resources and Prompts.
- Standardize input validation, structured results, error codes, and operation identifiers.
- Report effective capabilities, policy, and limits in `workspace_info`.
- Support progress/cancellation for operations that can run for a long time, where supported by the selected MCP transport/library.

**Definition of done:** protocol-level tests verify discovery, invocation, permissions, errors, and long-running operation behavior.

### Phase 8 — Security review, performance, documentation, and release
- Run adversarial filesystem tests, resource/DoS tests, and cross-platform integration tests.
- Review dependency and platform-specific behavior.
- Document permission configuration, threat model, recovery, terminal policy, Git confirmation, and migration.
- Update packaging and release artifacts only for capabilities actually shipped.

**Definition of done:** Linux and Windows CI pass; documentation matches runtime behavior; release notes identify implemented capabilities and known limitations.

## Delivery discipline

- Complete one phase at a time.
- Run formatting, checks, unit tests, integration tests, and relevant security tests before committing.
- Commit and push each completed phase to `main`; do not start the next phase until the previous phase is pushed.
- If CI fails, fix the phase and push a follow-up commit before proceeding.
- Update this roadmap and README whenever actual scope changes.
