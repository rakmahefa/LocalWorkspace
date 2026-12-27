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


# ---- régressions issues de la revue -------------------------------------------------------

import os  # noqa: E402
import time  # noqa: E402


@pytest.mark.skipif(os.name != "posix", reason="liens symboliques POSIX")
def test_search_and_find_do_not_follow_symlinks_outside_workspace(ws, root, tmp_path):
    secret = tmp_path / "outside-secret.txt"
    secret.write_text("TOP_SECRET=hunter2\n")
    (root / "innocent.txt").symlink_to(secret)
    (root / "broken.txt").symlink_to(tmp_path / "does-not-exist")
    ws.write_file("real.txt", "TOP_SECRET is not here\n")
    assert "hunter2" not in ws.search_text("TOP_SECRET")
    assert "innocent.txt" not in ws.find_files("*.txt")
    assert "real.txt" in ws.find_files("*.txt")


@pytest.mark.skipif(os.name != "posix", reason="liens symboliques POSIX")
def test_symlink_inside_workspace_is_still_searchable(ws, root):
    ws.write_file("target.txt", "needle\n")
    (root / "alias.txt").symlink_to(root / "target.txt")
    assert "alias.txt" in ws.search_text("needle")


def test_read_file_truncates_huge_single_line(root):
    ws = Workspace(PathGuard([str(root)]), max_output_chars=30_000)
    (root / "min.js").write_text("x" * 1_900_000 + "\nsecond line\n")
    out = ws.read_file("min.js")
    assert len(out) < 5_000
    assert "line truncated" in out and "1898000 more characters" in out
    assert "second line" in out  # la suite du fichier reste lisible


def test_read_file_caps_total_output_and_gives_resume_offset(root):
    ws = Workspace(PathGuard([str(root)]), max_output_chars=10_000)
    (root / "many.txt").write_text("".join(f"{'y' * 1500}\n" for _ in range(100)))
    out = ws.read_file("many.txt", limit=10_000)
    assert len(out) <= 10_000 + 200
    assert "more available: offset=" in out
    resume = int(out.rsplit("offset=", 1)[1].rstrip("]"))
    assert f"{resume:>6}\t" in ws.read_file("many.txt", offset=resume, limit=1)


def test_read_file_normal_behaviour_unchanged(ws):
    ws.write_file("n.txt", "a\r\nb\r\nc")
    assert ws.read_file("n.txt", line_numbers=False) == "a\nb\nc"
    assert "offset=3" in ws.read_file("n.txt", limit=2)


def test_catastrophic_regex_is_stopped_not_frozen(root):
    ws = Workspace(PathGuard([str(root)]), search_timeout=2)
    (root / "a.txt").write_text("a" * 40 + "b\n")
    start = time.monotonic()
    with pytest.raises(ValueError, match="catastrophic backtracking"):
        ws.search_text(r"(a+)+$")
    assert time.monotonic() - start < 8
    assert "a.txt:1" in ws.search_text("^a+b$")  # le serveur reste utilisable


def test_search_errors_keep_their_type(ws):
    with pytest.raises(ValueError, match="Invalid regular expression"):
        ws.search_text("(")
    with pytest.raises(PermissionError):
        ws.search_text("x", path="../..")
