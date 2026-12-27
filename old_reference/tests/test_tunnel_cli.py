"""Régression : le tunnel doit s'arrêter avec le démon, même sur SIGTERM (uvicorn ré-émet le signal)."""

import os
import signal
import socket
import subprocess
import sys
import time

import pytest

pytestmark = pytest.mark.skipif(os.name != "posix", reason="signaux POSIX")


def _alive(pid: int) -> bool:
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    return True


@pytest.mark.parametrize("sig", [signal.SIGTERM, signal.SIGINT])
def test_tunnel_is_stopped_with_daemon(tmp_path, root, sig):
    pidfile = tmp_path / "tunnel.pid"
    fake = tmp_path / "bin" / "cloudflared"
    fake.parent.mkdir()
    fake.write_text(
        f"#!{sys.executable}\n"
        "import os, sys, time\n"
        f"open({str(pidfile)!r}, 'w').write(str(os.getpid()))\n"
        "print('INF https://regress-test.trycloudflare.com', file=sys.stderr, flush=True)\n"
        "time.sleep(120)\n"
    )
    fake.chmod(0o755)
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    env = {**os.environ, "PATH": f"{fake.parent}{os.pathsep}{os.environ['PATH']}"}
    src = os.path.join(os.path.dirname(__file__), "..", "src")
    env["PYTHONPATH"] = src + os.pathsep + env.get("PYTHONPATH", "")
    daemon = subprocess.Popen(
        [sys.executable, "-m", "localworkspace", "serve", "-r", str(root),
         "--tunnel", "cloudflared", "--port", str(port)],
        env=env, stderr=subprocess.PIPE, text=True,
    )  # fmt: skip
    try:
        for line in daemon.stderr:  # attend la bannière
            if "mcp?token=" in line:
                break
        tunnel_pid = int(pidfile.read_text())
        assert _alive(tunnel_pid)
        time.sleep(0.5)
        daemon.send_signal(sig)
        daemon.wait(timeout=15)
        for _ in range(30):
            if not _alive(tunnel_pid):
                break
            time.sleep(0.1)
        assert not _alive(tunnel_pid), "le tunnel est resté actif après l'arrêt du démon"
    finally:
        if daemon.poll() is None:
            daemon.kill()
