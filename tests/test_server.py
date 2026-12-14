import asyncio

from localworkspace.server import build_http_app, build_server


def run(coro):
    return asyncio.run(coro)


def _names(mcp):
    return {t.name for t in run(mcp.list_tools())}


def test_all_tools_registered(cfg):
    names = _names(build_server(cfg))
    assert {"workspace_info", "run_command", "read_file", "edit_file", "write_file",
            "start_process", "read_process", "stop_process", "search_text"} <= names  # fmt: skip


def test_read_only_mode_hides_mutating_tools(cfg):
    cfg.read_only = True
    names = _names(build_server(cfg))
    assert "read_file" in names and "workspace_info" in names
    assert not names & {"run_command", "write_file", "edit_file", "start_process", "stop_process"}


def test_http_app_requires_token(cfg):
    from starlette.testclient import TestClient

    with TestClient(build_http_app(cfg)) as client:
        assert client.post("/mcp", json={}).status_code == 401
        assert client.get("/health").status_code == 200


def test_tool_errors_reach_the_model(cfg):
    import pytest

    mcp = build_server(cfg)
    with pytest.raises(Exception, match="hors des workspaces"):
        run(mcp.call_tool("read_file", {"path": "../../etc/passwd"}))
