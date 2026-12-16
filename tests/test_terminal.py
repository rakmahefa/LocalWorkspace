import asyncio
import sys

import pytest

from localworkspace import terminal

PY = f'"{sys.executable}"'


def run(coro):
    return asyncio.run(coro)


def test_run_command_success(root):
    r = run(terminal.run_command("echo hello", str(root), 10, 10_000))
    assert r.exit_code == 0 and "hello" in r.output and not r.timed_out


def test_run_command_failure_merges_stderr(root):
    r = run(terminal.run_command(f"{PY} -c \"import sys; sys.stderr.write('boom'); sys.exit(3)\"", str(root), 10, 10_000))
    assert r.exit_code == 3 and "boom" in r.output


def test_run_command_uses_cwd(root):
    (root / "sub").mkdir()
    r = run(terminal.run_command(f"{PY} -c \"import os; print(os.getcwd())\"", str(root / "sub"), 10, 10_000))
    assert r.output.strip().endswith("sub")


def test_timeout_kills_and_keeps_partial_output(root):
    cmd = f"{PY} -c \"import time; print('partial', flush=True); time.sleep(30)\""
    r = run(terminal.run_command(cmd, str(root), 1, 10_000))
    assert r.timed_out and "partial" in r.output
    assert r.duration < 10


def test_stdin_is_closed(root):
    r = run(terminal.run_command(f"{PY} -c \"print(repr(input()))\"", str(root), 10, 10_000))
    assert r.exit_code != 0  # EOFError : pas de blocage


def test_output_truncation():
    out = terminal.truncate("x" * 1000, 100)
    assert "truncated" in out and len(out) < 300


def test_process_manager_lifecycle(root):
    async def scenario():
        pm = terminal.ProcessManager()
        mp = await pm.start(f"{PY} -u -c \"import sys\nfor l in sys.stdin: print('echo:'+l.strip())\"", str(root))
        await pm.send_input(mp.id, "ping\n")
        for _ in range(50):
            await asyncio.sleep(0.1)
            out = pm.read(mp.id, everything=True)
            if "echo:ping" in out:
                break
        assert "echo:ping" in out and "running" in out
        assert "no new output" in pm.read(mp.id)  # already read
        assert mp.id in pm.list()
        await pm.stop(mp.id)
        assert "No background processes" in pm.list()

    run(scenario())


def test_process_manager_bounds_retained_exited_processes(root):
    async def scenario():
        pm = terminal.ProcessManager(max_retained_exited=2)
        process_ids = []
        for value in range(4):
            mp = await pm.start(f'{PY} -c "print({value})"', str(root))
            await mp.proc.wait()
            if mp.reader:
                await mp.reader
            process_ids.append(mp.id)

        assert set(pm._procs) == set(process_ids[-2:])
        with pytest.raises(ValueError, match="Unknown process id"):
            pm.read(process_ids[0])
        assert "3" in pm.read(process_ids[-1], everything=True)
        await pm.shutdown()

    run(scenario())


def test_stop_oldest_process_when_many_exited_are_retained(root):
    """Régression : la fin du lecteur élaguait l'entrée avant que stop() ne la relise."""

    async def scenario():
        pm = terminal.ProcessManager(max_retained_exited=16)
        old = await pm.start(f"{PY} -c \"import time; print('bye', flush=True); time.sleep(300)\"", str(root))
        for _ in range(17):
            await pm.start("true", str(root))
        await asyncio.sleep(1.0)
        out = await pm.stop(old.id)  # ne doit pas lever ValueError
        assert "bye" in out
        assert old.id not in pm._procs
        assert not old.running

    run(scenario())
