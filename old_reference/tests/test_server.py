import asyncio
import threading

import pytest

from localworkspace import server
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


@pytest.mark.parametrize(
    ("tool_name", "workspace_method", "arguments"),
    [
        ("list_directory", "list_directory", {}),
        ("read_file", "read_file", {"path": "sample.txt"}),
        ("write_file", "write_file", {"path": "sample.txt", "content": "new"}),
        ("edit_file", "edit_file", {"path": "sample.txt", "old_string": "old", "new_string": "new"}),
    ],
)
def test_file_tools_do_not_block_event_loop(cfg, monkeypatch, tool_name, workspace_method, arguments):
    release = threading.Event()

    def blocking_method(*_args, **_kwargs):
        release.wait(timeout=1)
        return "ok"

    monkeypatch.setattr(server.Workspace, workspace_method, blocking_method)
    mcp = build_server(cfg)
    timer = threading.Timer(0.2, release.set)

    async def invoke():
        call = asyncio.create_task(mcp.call_tool(tool_name, arguments))
        await asyncio.sleep(0.01)
        assert not call.done(), f"{tool_name} blocked the event loop"
        return await call

    timer.start()
    try:
        assert run(invoke())
    finally:
        release.set()
        timer.cancel()


def test_http_app_requires_token(cfg):
    from starlette.testclient import TestClient

    with TestClient(build_http_app(cfg)) as client:
        assert client.post("/mcp", json={}).status_code == 401
        assert client.get("/health").status_code == 200


def test_mcp_server_info_reports_localworkspace_version(cfg):
    from localworkspace import __version__
    from starlette.testclient import TestClient

    request = {
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": {"name": "test-client", "version": "0.0.0"},
        },
    }
    headers = {"Authorization": f"Bearer {cfg.token}", "Host": "localhost:8000"}
    with TestClient(build_http_app(cfg)) as client:
        response = client.post("/mcp", headers=headers, json=request)

    assert response.status_code == 200
    assert response.json()["result"]["serverInfo"]["version"] == __version__


def test_tool_errors_reach_the_model(cfg):
    import pytest

    mcp = build_server(cfg)
    with pytest.raises(Exception, match="outside the allowed workspaces"):
        run(mcp.call_tool("read_file", {"path": "../../etc/passwd"}))


def test_process_reads_and_lists_are_audited_without_output(cfg):
    import base64
    import json
    import sys

    mcp = build_server(cfg)
    encoded_output = base64.b64encode(b"private-output").decode()
    command = f"{sys.executable} -c \"import base64; print(base64.b64decode('{encoded_output}').decode())\""

    async def invoke():
        started = await mcp.call_tool("start_process", {"command": command})
        process_id = started.content[0].text.split("id=", 1)[1].split()[0]
        await asyncio.sleep(0.2)
        await mcp.call_tool("read_process", {"process_id": process_id})
        await mcp.call_tool("list_processes", {})
        await mcp.call_tool("stop_process", {"process_id": process_id})

    run(invoke())
    entries = [json.loads(line) for line in server.audit.audit_path().read_text().splitlines()]
    reads = [entry for entry in entries if entry["tool"] == "read_process"]
    listings = [entry for entry in entries if entry["tool"] == "list_processes"]
    assert len(reads) == 1 and reads[0]["process_id"]
    assert len(listings) == 1
    assert "private-output" not in server.audit.audit_path().read_text()


def test_server_lifespan_stops_background_processes(cfg):
    mcp = build_server(cfg)

    async def invoke():
        async with mcp.settings.lifespan(mcp):
            await mcp.call_tool("start_process", {"command": "sleep 60"})
        result = await mcp.call_tool("list_processes", {})
        assert result.content[0].text == "No background processes."

    run(invoke())
