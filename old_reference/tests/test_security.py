import pytest
from starlette.testclient import TestClient

from localworkspace.security import AuthMiddleware, PathGuard
from starlette.applications import Starlette
from starlette.responses import PlainTextResponse
from starlette.routing import Route


def test_relative_and_absolute_paths_inside_root(root):
    g = PathGuard([str(root)])
    assert g.resolve("a/b.txt") == (root / "a" / "b.txt").resolve()
    assert g.resolve(str(root / "x")) == (root / "x").resolve()
    assert g.resolve(None) == root.resolve()


@pytest.mark.parametrize("bad", ["../escape", "/etc/passwd", "a/../../x"])
def test_escape_is_refused(root, bad):
    with pytest.raises(PermissionError):
        PathGuard([str(root)]).resolve(bad)


def test_symlink_escape_is_refused(root, tmp_path):
    outside = tmp_path / "outside"
    outside.mkdir()
    (root / "link").symlink_to(outside)
    with pytest.raises(PermissionError):
        PathGuard([str(root)]).resolve("link/secret.txt")


def test_sibling_prefix_is_not_inside(root, tmp_path):
    sibling = tmp_path / (root.name + "-evil")
    sibling.mkdir()
    with pytest.raises(PermissionError):
        PathGuard([str(root)]).resolve(str(sibling))


def _client(token="s3cret"):
    async def ok(request):
        return PlainTextResponse("hello")

    return TestClient(AuthMiddleware(Starlette(routes=[Route("/mcp", ok)]), token))


def test_auth_required():
    c = _client()
    assert c.get("/mcp").status_code == 401
    assert c.get("/mcp", headers={"Authorization": "Bearer wrong"}).status_code == 401


def test_auth_accepts_bearer_header_and_query():
    c = _client()
    assert c.get("/mcp", headers={"Authorization": "Bearer s3cret"}).text == "hello"
    assert c.get("/mcp", headers={"X-LocalWorkspace-Token": "s3cret"}).status_code == 200
    assert c.get("/mcp?token=s3cret").status_code == 200


def test_health_is_open():
    assert _client().get("/health").json()["status"] == "ok"
