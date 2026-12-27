import sys

import pytest
from starlette.testclient import TestClient

from localworkspace import tunnel
from localworkspace.server import build_http_app

CF = tunnel.PROVIDERS["cloudflared"]
NG = tunnel.PROVIDERS["ngrok"]


def test_extract_cloudflared_url():
    line = "2026-12-14T08:00:00Z INF |  https://quiet-river-1234.trycloudflare.com   |"
    assert tunnel.extract_url(CF, line) == "https://quiet-river-1234.trycloudflare.com"


def test_cloudflared_error_url_is_ignored():
    line = 'ERR failed to request quick Tunnel: Post "https://api.trycloudflare.com/tunnel"'
    assert tunnel.extract_url(CF, line) is None


def test_extract_ngrok_url_only_on_started_line():
    ok = 't=2026 lvl=info msg="started tunnel" obj=tunnels name=command_line addr=http://localhost:8765 url=https://ab-12.ngrok-free.app'
    other = 'msg="update available" url=https://dashboard.ngrok.com/get-started'
    assert tunnel.extract_url(NG, ok) == "https://ab-12.ngrok-free.app"
    assert tunnel.extract_url(NG, other) is None


def _fake(script):
    return [sys.executable, "-u", "-c", script]


def test_start_and_stop_with_fake_tunnel():
    script = "import time; print('boot'); print('INF https://fake-one.trycloudflare.com ok'); time.sleep(60)"
    t = tunnel.start_tunnel("cloudflared", 8765, timeout=10, command=_fake(script))
    assert t.url == "https://fake-one.trycloudflare.com"
    assert t.host == "fake-one.trycloudflare.com"
    assert t._proc.poll() is None
    t.stop()
    assert t._proc.poll() is not None


def test_tunnel_that_dies_reports_its_output():
    with pytest.raises(tunnel.TunnelError, match="kaboom"):
        tunnel.start_tunnel("cloudflared", 8765, timeout=10, command=_fake("print('kaboom')"))


def test_tunnel_timeout():
    with pytest.raises(tunnel.TunnelError, match="Aucune URL"):
        tunnel.start_tunnel("cloudflared", 8765, timeout=1, command=_fake("import time; time.sleep(30)"))


def test_missing_binary_gives_install_hint(monkeypatch):
    monkeypatch.setattr(tunnel.shutil, "which", lambda _: None)
    with pytest.raises(tunnel.TunnelError, match="brew install cloudflared"):
        tunnel.start_tunnel("cloudflared", 8765)


def test_public_host_is_rejected_unless_allowed(cfg):
    host = "fake-one.trycloudflare.com"
    hdr = {"Host": host, "Accept": "application/json, text/event-stream", "Content-Type": "application/json"}
    url = f"/mcp?token={cfg.token}"
    with TestClient(build_http_app(cfg)) as client:
        assert client.post(url, json={}, headers=hdr).status_code == 421
    cfg.allowed_hosts = [host]
    with TestClient(build_http_app(cfg)) as client:
        assert client.post(url, json={}, headers=hdr).status_code not in (401, 421)
        assert client.post("/mcp", json={}, headers=hdr).status_code == 401  # sans jeton
