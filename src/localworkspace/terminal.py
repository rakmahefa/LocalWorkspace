"""Exécution de commandes shell et gestion de processus de longue durée."""

from __future__ import annotations

import asyncio
import contextlib
import os
import signal
import subprocess
import time
import uuid
from dataclasses import dataclass, field

MAX_BUFFER_BYTES = 2_000_000  # tampon de sortie conservé par processus d'arrière-plan


def truncate(text: str, limit: int) -> str:
    """Garde le début et la fin d'une sortie trop longue (les erreurs sont souvent à la fin)."""
    if len(text) <= limit:
        return text
    head = limit // 3
    tail = limit - head
    cut = len(text) - limit
    return f"{text[:head]}\n\n… [{cut} characters truncated] …\n\n{text[-tail:]}"


def _env() -> dict[str, str]:
    env = os.environ.copy()
    env.setdefault("TERM", "dumb")
    env["PAGER"] = "cat"
    env["GIT_PAGER"] = "cat"
    env["GIT_TERMINAL_PROMPT"] = "0"  # jamais de prompt interactif bloquant
    env["PYTHONUNBUFFERED"] = "1"
    return env


def _spawn_kwargs() -> dict:
    if os.name == "posix":
        return {"start_new_session": True}  # nouveau groupe : on pourra tuer l'arbre entier
    return {"creationflags": subprocess.CREATE_NEW_PROCESS_GROUP}  # type: ignore[attr-defined]


async def _kill_tree(proc: asyncio.subprocess.Process, grace: float = 0.0) -> None:
    """Arrête le processus et tous ses descendants (SIGTERM si grace>0, puis SIGKILL)."""
    if proc.returncode is not None:
        return
    if os.name == "posix":
        if grace > 0:
            with contextlib.suppress(ProcessLookupError, PermissionError):
                os.killpg(proc.pid, signal.SIGTERM)
            with contextlib.suppress(asyncio.TimeoutError):
                await asyncio.wait_for(proc.wait(), grace)
        with contextlib.suppress(ProcessLookupError, PermissionError):
            os.killpg(proc.pid, signal.SIGKILL)
    else:
        await asyncio.to_thread(
            subprocess.run,
            ["taskkill", "/F", "/T", "/PID", str(proc.pid)],
            capture_output=True,
        )
    with contextlib.suppress(asyncio.TimeoutError):
        await asyncio.wait_for(proc.wait(), 5)


@dataclass
class CommandResult:
    exit_code: int | None
    timed_out: bool
    output: str
    duration: float
    cwd: str

    def format(self) -> str:
        if self.timed_out:
            status = f"TIMEOUT (process stopped after {self.duration:.0f}s)"
        else:
            status = f"exit_code={self.exit_code}"
        header = f"[{status} | {self.duration:.2f}s | cwd={self.cwd}]"
        return f"{header}\n{self.output}" if self.output else f"{header}\n(no output)"


async def run_command(command: str, cwd: str, timeout: float, max_chars: int) -> CommandResult:
    """Exécute une commande shell, stdout+stderr fusionnés, avec timeout dur."""
    start = time.monotonic()
    proc = await asyncio.create_subprocess_shell(
        command,
        cwd=cwd,
        env=_env(),
        stdin=asyncio.subprocess.DEVNULL,
        stdout=asyncio.subprocess.PIPE,
        stderr=asyncio.subprocess.STDOUT,
        **_spawn_kwargs(),
    )
    buf = bytearray()

    async def pump() -> None:
        assert proc.stdout is not None
        while chunk := await proc.stdout.read(8192):
            buf.extend(chunk)
            if len(buf) > MAX_BUFFER_BYTES:
                del buf[: len(buf) - MAX_BUFFER_BYTES]

    reader = asyncio.create_task(pump())
    timed_out = False
    try:
        await asyncio.wait_for(proc.wait(), timeout)
    except asyncio.TimeoutError:
        timed_out = True
        await _kill_tree(proc)
    finally:
        # Laisse le temps de vider le tube ; un petit-fils orphelin pourrait le garder ouvert.
        with contextlib.suppress(asyncio.TimeoutError):
            await asyncio.wait_for(asyncio.shield(reader), 2)
        if not reader.done():
            reader.cancel()
    text = bytes(buf).decode("utf-8", errors="replace")
    return CommandResult(
        exit_code=None if timed_out else proc.returncode,
        timed_out=timed_out,
        output=truncate(text, max_chars),
        duration=time.monotonic() - start,
        cwd=cwd,
    )


@dataclass
class ManagedProcess:
    id: str
    command: str
    cwd: str
    proc: asyncio.subprocess.Process
    started: float = field(default_factory=time.monotonic)
    buffer: bytearray = field(default_factory=bytearray)
    dropped: int = 0  # octets déjà éjectés du tampon (offset absolu)
    read_pos: int = 0  # offset absolu du prochain octet non lu
    reader: asyncio.Task | None = None

    @property
    def running(self) -> bool:
        return self.proc.returncode is None

    def status(self) -> str:
        if self.running:
            return "running"
        return f"exited({self.proc.returncode})"


class ProcessManager:
    """Background processes (dev servers, watchers, REPLs, etc.) controlled by the AI."""

    def __init__(self, max_chars: int = 30_000, max_processes: int = 16,
                 max_retained_exited: int = 16):
        self.max_chars = max_chars
        self.max_processes = max_processes
        self.max_retained_exited = max(0, max_retained_exited)
        self._procs: dict[str, ManagedProcess] = {}

    def _prune_exited(self, keep: str | None = None) -> None:
        """Keep only the newest exited processes, preserving a process being accessed."""
        exited = [pid for pid, mp in self._procs.items() if not mp.running and pid != keep]
        excess = len(exited) - self.max_retained_exited
        for pid in exited[:max(0, excess)]:
            del self._procs[pid]

    async def _pump(self, mp: ManagedProcess) -> None:
        assert mp.proc.stdout is not None
        while chunk := await mp.proc.stdout.read(8192):
            mp.buffer.extend(chunk)
            excess = len(mp.buffer) - MAX_BUFFER_BYTES
            if excess > 0:
                del mp.buffer[:excess]
                mp.dropped += excess
        await mp.proc.wait()
        self._prune_exited()

    def _get(self, pid: str) -> ManagedProcess:
        try:
            return self._procs[pid]
        except KeyError:
            raise ValueError(f"Unknown process id: {pid!r} (see list_processes)") from None

    async def start(self, command: str, cwd: str) -> ManagedProcess:
        self._prune_exited()
        alive = sum(1 for p in self._procs.values() if p.running)
        if alive >= self.max_processes:
            raise RuntimeError(f"Too many active processes ({alive}). Stop one with stop_process.")
        proc = await asyncio.create_subprocess_shell(
            command,
            cwd=cwd,
            env=_env(),
            stdin=asyncio.subprocess.PIPE,
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.STDOUT,
            **_spawn_kwargs(),
        )
        mp = ManagedProcess(id=uuid.uuid4().hex[:8], command=command, cwd=cwd, proc=proc)
        mp.reader = asyncio.create_task(self._pump(mp))
        self._procs[mp.id] = mp
        return mp

    def read(self, pid: str, everything: bool = False) -> str:
        self._prune_exited(keep=pid)
        return self._render(self._get(pid), everything)

    def _render(self, mp: ManagedProcess, everything: bool = False) -> str:
        absolute_end = mp.dropped + len(mp.buffer)
        start = mp.dropped if everything else max(mp.read_pos, mp.dropped)
        lost = max(0, mp.dropped - mp.read_pos) if not everything else 0
        text = bytes(mp.buffer[start - mp.dropped :]).decode("utf-8", errors="replace")
        mp.read_pos = absolute_end
        prefix = f"[{lost} bytes lost: output buffer limit exceeded]\n" if lost else ""
        header = f"[{mp.id} | {mp.status()} | {mp.command}]"
        body = truncate(prefix + text, self.max_chars)
        return f"{header}\n{body}" if body else f"{header}\n(no new output)"

    async def send_input(self, pid: str, data: str) -> None:
        self._prune_exited(keep=pid)
        mp = self._get(pid)
        if not mp.running or mp.proc.stdin is None:
            raise RuntimeError(f"Process {pid} is no longer running.")
        mp.proc.stdin.write(data.encode("utf-8"))
        await mp.proc.stdin.drain()

    async def stop(self, pid: str) -> str:
        self._prune_exited(keep=pid)
        mp = self._get(pid)
        await _kill_tree(mp.proc, grace=3.0)
        if mp.reader:
            with contextlib.suppress(asyncio.TimeoutError, asyncio.CancelledError):
                await asyncio.wait_for(asyncio.shield(mp.reader), 2)
        # On garde `mp` : la fin du lecteur a pu élaguer l'entrée du dictionnaire entre-temps.
        final = self._render(mp)
        self._procs.pop(pid, None)
        return final

    def list(self) -> str:
        self._prune_exited()
        if not self._procs:
            return "No background processes."
        lines = []
        for mp in self._procs.values():
            age = time.monotonic() - mp.started
            lines.append(f"{mp.id}  {mp.status():<12} {age:>6.0f}s  {mp.cwd}$ {mp.command}")
        return "\n".join(lines)

    async def shutdown(self) -> None:
        for pid in list(self._procs):
            with contextlib.suppress(Exception):
                await self.stop(pid)
