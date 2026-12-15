import pytest

from localworkspace.security import PathGuard
from localworkspace.workspace import Workspace


@pytest.fixture
def ws(root):
    return Workspace(PathGuard([str(root)]))


def test_write_read_roundtrip(ws, root):
    ws.write_file("src/a.py", "one\ntwo\nthree\n")
    assert (root / "src" / "a.py").read_text() == "one\ntwo\nthree\n"
    out = ws.read_file("src/a.py")
    assert "     2\ttwo" in out
    assert "three" in out


def test_read_offset_limit(ws):
    ws.write_file("f.txt", "\n".join(f"l{i}" for i in range(1, 11)))
    out = ws.read_file("f.txt", offset=3, limit=2)
    assert "l3" in out and "l4" in out and "l5" not in out
    assert "offset=5" in out


def test_binary_not_displayed(ws, root):
    (root / "b.bin").write_bytes(b"\x00\x01\x02")
    assert "binary file" in ws.read_file("b.bin")


def test_edit_unique(ws, root):
    ws.write_file("f.py", "x = 1\ny = 2\n")
    out = ws.edit_file("f.py", "y = 2", "y = 3")
    assert "+y = 3" in out
    assert (root / "f.py").read_text() == "x = 1\ny = 3\n"


def test_edit_ambiguous_and_missing(ws):
    ws.write_file("f.py", "a\na\n")
    with pytest.raises(ValueError, match="must not be identical"):
        ws.edit_file("f.py", "a", "a")
    with pytest.raises(ValueError, match="appears 2 times"):
        ws.edit_file("f.py", "a", "b")
    with pytest.raises(ValueError, match="not found"):
        ws.edit_file("f.py", "zzz", "b")
    assert "2 replacement(s)" in ws.edit_file("f.py", "a", "b", replace_all=True)


def test_edit_preserves_crlf(ws, root):
    (root / "w.txt").write_bytes(b"a\r\nb\r\nc\r\n")
    ws.edit_file("w.txt", "a\nb", "A\nB")
    assert (root / "w.txt").read_bytes() == b"A\r\nB\r\nc\r\n"


def test_write_refuses_outside(ws):
    with pytest.raises(PermissionError):
        ws.write_file("../nope.txt", "x")


def test_list_directory_skips_hidden_and_ignored(ws, root):
    (root / "node_modules" / "pkg").mkdir(parents=True)
    (root / "node_modules" / "pkg" / "i.js").write_text("x")
    (root / ".secret").write_text("x")
    (root / "src").mkdir()
    (root / "src" / "m.py").write_text("x")
    out = ws.list_directory(depth=3)
    assert "src/" in out and "m.py" in out
    assert ".secret" not in out
    assert "i.js" not in out  # node_modules listé mais pas déplié


def test_search_and_find(ws):
    ws.write_file("a.py", "def hello():\n    return 1\n")
    ws.write_file("sub/b.txt", "hello world\n")
    hits = ws.search_text("hello", glob="*.py")
    assert "a.py:1:def hello" in hits and "b.txt" not in hits
    assert "No results" in ws.search_text("zzzzz")
    assert "sub/b.txt" in ws.find_files("**/*.txt")
    assert "a.py" in ws.find_files("*.py")
