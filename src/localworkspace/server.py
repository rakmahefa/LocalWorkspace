"""Serveur MCP LocalWorkspace : expose le terminal et les fichiers de la machine locale."""

import asyncio
import functools
import getpass
import platform
import shutil
import sys
from pathlib import Path

from mcp.types import ToolAnnotations
from starlette.applications import Starlette

try:  # mcp >= 2
    from mcp.server.mcpserver import MCPServer as _Server
    from mcp.server.mcpserver.exceptions import ToolError
    _SERVER_SUPPORTS_VERSION = True
except ImportError:  # mcp 1.x
    from mcp.server.fastmcp import FastMCP as _Server
    from mcp.server.fastmcp.exceptions import ToolError
    _SERVER_SUPPORTS_VERSION = False

try:
    from mcp.server.transport_security import TransportSecuritySettings
except ImportError:  # pragma: no cover
    TransportSecuritySettings = None

from . import __version__, audit, terminal
from .config import Config
from .security import AuthMiddleware, PathGuard
from .workspace import Workspace

INSTRUCTIONS = """\
LocalWorkspace gives you a SECOND workspace: the user's own computer. It does not replace \
your usual tools or rules; keep applying your own judgment and restrictions.

- Call workspace_info first to learn the OS, shell, workspace roots and available toolchains.
- Use run_command for builds, tests, git, package managers. Commands are non-interactive \
(stdin is closed); use start_process for dev servers, watchers or anything long-running.
- Through a Cloudflare quick tunnel, avoid waiting on run_command for long jobs: Cloudflare \
may close proxied requests after about 100 seconds. Use start_process and poll read_process instead.
- File tools are confined to the workspace roots. Prefer edit_file (exact, unique \
replacements) over rewriting whole files with write_file.
- This is the user's real machine: be careful with destructive commands, and explain \
non-trivial side effects before running them.
"""

_TOOLCHAINS = ["git", "python3", "python", "pip", "node", "npm", "pnpm", "yarn", "cargo",
               "go", "java", "mvn", "gradle", "make", "cmake", "gcc", "docker", "rg"]  # fmt: skip


def _annotations(read_only: bool, destructive: bool = False, idempotent: bool = False):
    fields = ToolAnnotations.model_fields
    if "readOnlyHint" in fields:  # mcp 1.x
        kw = dict(readOnlyHint=read_only, destructiveHint=destructive,
                  idempotentHint=idempotent, openWorldHint=False)  # fmt: skip
    else:  # mcp 2.x
        kw = dict(read_only_hint=read_only, destructive_hint=destructive,
                  idempotent_hint=idempotent, open_world_hint=False)  # fmt: skip
    return ToolAnnotations(**kw)


def build_server(cfg: Config):
    guard = PathGuard(cfg.roots)
    ws = Workspace(guard, cfg.max_file_bytes)
    procs = terminal.ProcessManager(cfg.max_output_chars)
    file_write_lock = asyncio.Lock()

    async def mutate_file(method, *args):
        async with file_write_lock:
            worker = asyncio.create_task(asyncio.to_thread(method, *args))
            try:
                return await asyncio.shield(worker)
            except asyncio.CancelledError:
                # Keep mutations serialized until the thread finishes; cancellation cannot stop it.
                try:
                    await worker
                except Exception:
                    pass
                raise

    if _SERVER_SUPPORTS_VERSION:
        mcp = _Server("LocalWorkspace", version=__version__, instructions=INSTRUCTIONS)
    else:
        mcp = _Server("LocalWorkspace", instructions=INSTRUCTIONS)
    mcp._lw_processes = procs  # accessible pour l'arrêt propre / les tests

    def tool(*, read_only: bool, destructive: bool = False, idempotent: bool = False,
             mutating: bool = False):  # fmt: skip
        """Enregistre un outil ; en mode lecture seule, les outils qui modifient sont omis."""

        def decorator(fn):
            if cfg.read_only and mutating:
                return fn

            @functools.wraps(fn)
            async def safe(*args, **kwargs):
                # Le SDK masque les exceptions inattendues ; ToolError transmet le message à l'IA.
                try:
                    return await fn(*args, **kwargs)
                except (OSError, ValueError, RuntimeError) as exc:
                    raise ToolError(f"{type(exc).__name__}: {exc}") from None

            return mcp.tool(annotations=_annotations(read_only, destructive, idempotent))(safe)

        return decorator

    # ------------------------------------------------------------------ infos
    @tool(read_only=True, idempotent=True)
    async def workspace_info() -> str:
        """Describe the user's machine: OS, shell, workspace roots, read-only mode and which
        developer toolchains are installed. Call this first."""
        audit.log("workspace_info")
        roots = []
        for root in guard.roots:
            roots.append(f"  - {root}{'  (git)' if (root / '.git').exists() else ''}")
        tools = [f"{n} ({p})" for n in _TOOLCHAINS if (p := shutil.which(n))]
        return "\n".join([
            f"LocalWorkspace {__version__}",
            f"OS: {platform.system()} {platform.release()} ({platform.machine()})",
            f"User: {getpass.getuser()}   Home: {Path.home()}",
            f"Python (daemon): {sys.version.split()[0]}",
            f"Mode: {'READ-ONLY (no writes, no commands)' if cfg.read_only else 'read-write'}",
            f"Default timeout: {cfg.default_timeout}s (max {cfg.max_timeout}s)",
            "Workspace roots (first = default working directory):",
            *roots,
            "Installed tools: " + (", ".join(tools) or "none detected"),
        ])  # fmt: skip

    # --------------------------------------------------------------- fichiers
    @tool(read_only=True, idempotent=True)
    async def list_directory(path: str | None = None, depth: int = 1,
                             include_hidden: bool = False) -> str:  # fmt: skip
        """List a directory inside the workspace (default: the first workspace root).
        depth (1-6) expands subdirectories; heavy folders like node_modules are not expanded."""
        audit.log("list_directory", path=path, depth=depth)
        return await asyncio.to_thread(ws.list_directory, path, depth, include_hidden)

    @tool(read_only=True, idempotent=True)
    async def read_file(path: str, offset: int = 1, limit: int = 2000,
                        line_numbers: bool = True) -> str:  # fmt: skip
        """Read a text file. offset is the 1-based first line, limit the max number of lines.
        Output lines are prefixed with their number unless line_numbers=false."""
        audit.log("read_file", path=path, offset=offset, limit=limit)
        return await asyncio.to_thread(ws.read_file, path, offset, limit, line_numbers)

    @tool(read_only=True, idempotent=True)
    async def search_text(pattern: str, path: str | None = None, glob: str | None = None,
                          ignore_case: bool = False, max_results: int = 100) -> str:  # fmt: skip
        """Search file contents with a Python regular expression. Returns file:line:text.
        glob filters file names (e.g. '*.py'). Skips .git, node_modules, binaries, etc."""
        audit.log("search_text", pattern=pattern, path=path, glob=glob)
        return await asyncio.to_thread(ws.search_text, pattern, path, glob, ignore_case, max_results)

    @tool(read_only=True, idempotent=True)
    async def find_files(pattern: str, path: str | None = None, max_results: int = 200) -> str:
        """Find files by glob pattern on name or relative path (e.g. '*.toml', 'src/**/*.py')."""
        audit.log("find_files", pattern=pattern, path=path)
        return await asyncio.to_thread(ws.find_files, pattern, path, max_results)

    @tool(read_only=False, destructive=True, idempotent=True, mutating=True)
    async def write_file(path: str, content: str, create_dirs: bool = True) -> str:
        """Create or fully overwrite a text file (atomic write). For small changes to an
        existing file prefer edit_file."""
        audit.log("write_file", path=path, bytes=len(content))
        return await mutate_file(ws.write_file, path, content, create_dirs)

    @tool(read_only=False, destructive=True, mutating=True)
    async def edit_file(path: str, old_string: str, new_string: str,
                        replace_all: bool = False) -> str:  # fmt: skip
        """Replace old_string by new_string in a file. old_string must match exactly
        (including whitespace) and be unique unless replace_all=true. Returns a diff."""
        audit.log("edit_file", path=path, replace_all=replace_all)
        return await mutate_file(ws.edit_file, path, old_string, new_string, replace_all)

    # --------------------------------------------------------------- terminal
    @tool(read_only=False, destructive=True, mutating=True)
    async def run_command(command: str, cwd: str | None = None,
                          timeout: int | None = None) -> str:  # fmt: skip
        """Run a shell command on the user's machine and wait for it to finish.
        stdout and stderr are merged; stdin is closed (no interactive prompts).
        cwd must be inside a workspace root (default: first root). On timeout the whole
        process tree is killed: use start_process for long-running commands."""
        workdir = guard.resolve(cwd)
        seconds = max(1, min(timeout or cfg.default_timeout, cfg.max_timeout))
        audit.log("run_command", command=command, cwd=str(workdir), timeout=seconds)
        result = await terminal.run_command(command, str(workdir), seconds, cfg.max_output_chars)
        audit.log("run_command.done", exit_code=result.exit_code, timed_out=result.timed_out)
        return result.format()

    @tool(read_only=False, destructive=True, mutating=True)
    async def start_process(command: str, cwd: str | None = None) -> str:
        """Start a long-running command in the background (dev server, watcher, REPL).
        Returns a process id to use with read_process, send_process_input and stop_process."""
        workdir = guard.resolve(cwd)
        audit.log("start_process", command=command, cwd=str(workdir))
        mp = await procs.start(command, str(workdir))
        return f"Processus démarré : id={mp.id} (pid {mp.proc.pid}). Utilisez read_process pour voir sa sortie."

    @tool(read_only=True)
    async def read_process(process_id: str, everything: bool = False) -> str:
        """Read output produced by a background process since the last read
        (or everything still buffered if everything=true), plus its status."""
        audit.log("read_process", process_id=process_id, everything=everything)
        return procs.read(process_id, everything)

    @tool(read_only=False, mutating=True)
    async def send_process_input(process_id: str, text: str) -> str:
        """Write text to a background process's stdin (add a trailing newline to submit)."""
        audit.log("send_process_input", process_id=process_id, text=text)
        await procs.send_input(process_id, text)
        return "Envoyé."

    @tool(read_only=False, destructive=True, mutating=True)
    async def stop_process(process_id: str) -> str:
        """Stop a background process (and its children). Returns its remaining output."""
        audit.log("stop_process", process_id=process_id)
        return await procs.stop(process_id)

    @tool(read_only=True)
    async def list_processes() -> str:
        """List background processes started through start_process."""
        audit.log("list_processes")
        return procs.list()

    return mcp


def _transport_security(cfg: Config):
    if TransportSecuritySettings is None:
        return None
    hosts = ["127.0.0.1:*", "localhost:*", "[::1]:*"]
    origins = ["http://127.0.0.1:*", "http://localhost:*", "http://[::1]:*"]
    for host in cfg.allowed_hosts:
        hosts += [host, f"{host}:*"]
        origins += [f"https://{host}", f"http://{host}"]
    if cfg.host not in ("127.0.0.1", "localhost", "::1") and cfg.host != "0.0.0.0":
        hosts += [cfg.host, f"{cfg.host}:*"]
    return TransportSecuritySettings(
        enable_dns_rebinding_protection=True, allowed_hosts=hosts, allowed_origins=origins
    )


def build_http_app(cfg: Config, mcp=None) -> Starlette:
    """Application ASGI complète : endpoint MCP (/mcp) protégé par jeton, /health ouvert.

    Réponses JSON (pas de SSE) et sans session : certains tunnels, dont les « quick tunnels »
    Cloudflare, ne gèrent pas le streaming SSE, et le démon reste utilisable après un redémarrage.
    """
    mcp = mcp or build_server(cfg)
    security = _transport_security(cfg)
    settings = getattr(mcp, "settings", None)
    if settings is not None and "host" in type(settings).model_fields:  # mcp 1.x : réglages sur l'objet serveur
        settings.host, settings.port = cfg.host, cfg.port
        settings.json_response, settings.stateless_http = True, True
        if security is not None:
            settings.transport_security = security
        app = mcp.streamable_http_app()
    else:  # mcp 2.x
        app = mcp.streamable_http_app(
            transport_security=security, host=cfg.host, json_response=True, stateless_http=True
        )
    return AuthMiddleware(app, cfg.token)
