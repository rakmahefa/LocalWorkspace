"""Opérations sur les fichiers du workspace (lecture, écriture, édition, recherche)."""

from __future__ import annotations

import difflib
import fnmatch
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

from .security import PathGuard

IGNORED_DIRS = {
    ".git", ".hg", ".svn", "node_modules", "__pycache__", ".venv", "venv",
    ".mypy_cache", ".pytest_cache", ".ruff_cache", ".tox", "target", "dist", "build",
    ".next", ".cache", ".idea", ".gradle",
}  # fmt: skip


MAX_LINE_CHARS = 2000  # une ligne plus longue (fichier minifié…) est coupée dans read_file


def _is_binary(path: Path) -> bool:
    with path.open("rb") as fh:
        return b"\0" in fh.read(8192)


class Workspace:
    def __init__(
        self, guard: PathGuard, max_file_bytes: int = 2_000_000,
        max_output_chars: int = 30_000, search_timeout: float = 20.0,
    ):  # fmt: skip
        self.guard = guard
        self.max_file_bytes = max_file_bytes
        self.max_output_chars = max_output_chars
        self.search_timeout = search_timeout

    # ------------------------------------------------------------------ lecture
    def list_directory(
        self, path: str | None = None, depth: int = 1, include_hidden: bool = False,
        max_entries: int = 300,
    ) -> str:  # fmt: skip
        root = self.guard.resolve(path)
        if not root.is_dir():
            raise NotADirectoryError(f"Not a directory: {self.guard.display(root)}")
        depth = max(1, min(depth, 6))
        lines: list[str] = [f"{self.guard.display(root)}/"]
        count = 0
        truncated = False

        def walk(directory: Path, level: int) -> None:
            nonlocal count, truncated
            try:
                entries = sorted(
                    directory.iterdir(), key=lambda p: (not p.is_dir(), p.name.lower())
                )
            except PermissionError:
                lines.append("  " * level + "[access denied]")
                return
            for entry in entries:
                if not include_hidden and entry.name.startswith("."):
                    continue
                if count >= max_entries:
                    truncated = True
                    return
                count += 1
                is_dir = entry.is_dir() and not entry.is_symlink()
                suffix = "/" if is_dir else ""
                size = ""
                if not is_dir:
                    try:
                        size = f"  ({entry.stat().st_size} bytes)"
                    except OSError:
                        pass
                lines.append("  " * level + entry.name + suffix + size)
                if is_dir and level < depth and entry.name not in IGNORED_DIRS:
                    walk(entry, level + 1)

        walk(root, 1)
        if truncated:
            lines.append(f"… listing truncated at {max_entries} entries (narrow path or depth)")
        return "\n".join(lines)

    def read_file(
        self, path: str, offset: int = 1, limit: int = 2000, line_numbers: bool = True
    ) -> str:  # fmt: skip
        file = self.guard.resolve(path)
        if not file.is_file():
            raise FileNotFoundError(f"File not found: {self.guard.display(file)}")
        if _is_binary(file):
            return f"{self.guard.display(file)}: binary file ({file.stat().st_size} bytes), not displayed."
        offset = max(1, offset)
        limit = max(1, min(limit, 10_000))
        cap = max(self.max_output_chars, 4 * MAX_LINE_CHARS)
        out: list[str] = []
        used = 0
        resume: int | None = None  # première ligne non renvoyée, si la sortie est coupée
        n = 0
        with file.open("r", encoding="utf-8", errors="replace", newline="") as fh:
            while True:
                raw = fh.readline(MAX_LINE_CHARS + 1)
                if not raw:
                    break
                extra = 0
                if len(raw) > MAX_LINE_CHARS and not raw.endswith(("\n", "\r")):
                    while True:  # jette le reste d'une ligne trop longue sans le charger
                        rest = fh.readline(65536)
                        extra += len(rest.rstrip("\r\n"))
                        if not rest or rest.endswith(("\n", "\r")):
                            break
                n += 1
                if n < offset:
                    continue
                line = raw.rstrip("\r\n")
                if extra or len(line) > MAX_LINE_CHARS:
                    omitted = len(line) - MAX_LINE_CHARS + extra
                    line = f"{line[:MAX_LINE_CHARS]} … [line truncated: {omitted} more characters]"
                item = f"{n:>6}\t{line}" if line_numbers else line
                if n >= offset + limit or (out and used + len(item) + 1 > cap):
                    resume = n
                    break
                out.append(item)
                used += len(item) + 1
        if not out and offset > 1:
            return f"(file has fewer than {offset} lines)"
        text = "\n".join(out)
        if resume is not None:
            text += f"\n… [more available: offset={resume}]"
        return text

    # ----------------------------------------------------------------- écriture
    def write_file(self, path: str, content: str, create_dirs: bool = True) -> str:
        file = self.guard.resolve(path)
        data = content.encode("utf-8")
        if len(data) > self.max_file_bytes:
            raise ValueError(f"Content too large ({len(data)} > {self.max_file_bytes} bytes).")
        existed = file.exists()
        if file.is_dir():
            raise IsADirectoryError(f"{self.guard.display(file)} is a directory.")
        if create_dirs:
            file.parent.mkdir(parents=True, exist_ok=True)
        self._atomic_write(file, data)
        verb = "updated" if existed else "created"
        return f"{self.guard.display(file)} {verb} ({len(data)} bytes, {content.count(chr(10)) + 1} lines)"

    def edit_file(
        self, path: str, old_string: str, new_string: str, replace_all: bool = False
    ) -> str:  # fmt: skip
        file = self.guard.resolve(path)
        if not file.is_file():
            raise FileNotFoundError(f"File not found: {self.guard.display(file)}")
        if old_string == new_string:
            raise ValueError("old_string and new_string must not be identical.")
        if not old_string:
            raise ValueError("old_string must not be empty (use write_file).")
        with file.open("r", encoding="utf-8", newline="") as fh:
            original = fh.read()
        old, new = old_string, new_string
        if "\r\n" in original and "\r\n" not in old:  # respecte les fins de ligne CRLF
            old, new = old.replace("\n", "\r\n"), new.replace("\n", "\r\n")
        count = original.count(old)
        if count == 0:
            raise ValueError(
                "old_string not found. Check the exact indentation and whitespace "
                "(read the file again with read_file)."
            )
        if count > 1 and not replace_all:
            raise ValueError(
                f"old_string appears {count} times: add context to make it unique, "
                "or use replace_all=true."
            )
        updated = original.replace(old, new) if replace_all else original.replace(old, new, 1)
        self._atomic_write(file, updated.encode("utf-8"))
        diff = list(
            difflib.unified_diff(
                original.splitlines(), updated.splitlines(),
                self.guard.display(file), self.guard.display(file), lineterm="", n=2,
            )  # fmt: skip
        )
        shown = "\n".join(diff[:60]) + ("\n… (diff truncated)" if len(diff) > 60 else "")
        return f"{count if replace_all else 1} replacement(s) in {self.guard.display(file)}\n{shown}"

    @staticmethod
    def _atomic_write(file: Path, data: bytes) -> None:
        mode = file.stat().st_mode & 0o777 if file.exists() else None
        fd, tmp = tempfile.mkstemp(dir=file.parent, prefix=f".{file.name}.", suffix=".tmp")
        try:
            with os.fdopen(fd, "wb") as fh:
                fh.write(data)
            if mode is not None:
                os.chmod(tmp, mode)
            os.replace(tmp, file)
        except BaseException:
            if os.path.exists(tmp):
                os.unlink(tmp)
            raise

    # ---------------------------------------------------------------- recherche
    def _iter_files(self, root: Path):
        if root.is_file():
            yield root
            return
        for dirpath, dirnames, filenames in os.walk(root):
            dirnames[:] = sorted(d for d in dirnames if d not in IGNORED_DIRS)
            for name in sorted(filenames):
                file = Path(dirpath) / name
                if file.is_symlink() and not self._link_stays_inside(file):
                    continue  # un lien vers l'extérieur ne doit pas servir à lire hors du workspace
                yield file

    def _link_stays_inside(self, link: Path) -> bool:
        try:
            return self.guard.contains(link.resolve())
        except (OSError, RuntimeError):  # lien cassé ou boucle
            return False

    def search_text(
        self, pattern: str, path: str | None = None, glob: str | None = None,
        ignore_case: bool = False, max_results: int = 100,
    ) -> str:  # fmt: skip
        """Recherche par regex, exécutée dans un processus séparé tué au timeout.

        Le module `re` ne relâche jamais le GIL : une regex à retour arrière catastrophique,
        même lancée dans un thread, gèlerait tout le serveur (tous les clients, tous les outils).
        """
        root = self.guard.resolve(path)
        try:
            re.compile(pattern, re.IGNORECASE if ignore_case else 0)
        except re.error as exc:
            raise ValueError(f"Invalid regular expression: {exc}") from None
        request = {
            "roots": [str(r) for r in self.guard.roots], "max_file_bytes": self.max_file_bytes,
            "pattern": pattern, "path": str(root), "glob": glob,
            "ignore_case": ignore_case, "max_results": max_results,
        }  # fmt: skip
        try:
            done = subprocess.run(
                [sys.executable, "-m", "localworkspace._searchproc"],
                input=json.dumps(request).encode(), capture_output=True, timeout=self.search_timeout,
            )  # fmt: skip
        except subprocess.TimeoutExpired:
            raise ValueError(
                f"search_text exceeded {self.search_timeout:.0f}s and was stopped: the regular "
                "expression is probably too expensive (catastrophic backtracking) or the search "
                "too broad. Simplify the pattern or narrow path/glob."
            ) from None
        if done.returncode != 0:
            raise RuntimeError(f"search worker failed: {done.stderr.decode(errors='replace')[-300:]}")
        reply = json.loads(done.stdout.decode("utf-8"))
        if "error" in reply:
            kind = {"PermissionError": PermissionError, "ValueError": ValueError}.get(reply["error"], RuntimeError)
            raise kind(reply["message"])
        return reply["ok"]

    def search_text_inprocess(
        self, pattern: str, path: str | None = None, glob: str | None = None,
        ignore_case: bool = False, max_results: int = 100,
    ) -> str:  # fmt: skip
        root = self.guard.resolve(path)
        try:
            rx = re.compile(pattern, re.IGNORECASE if ignore_case else 0)
        except re.error as exc:
            raise ValueError(f"Invalid regular expression: {exc}") from None
        results: list[str] = []
        truncated = False
        for file in self._iter_files(root):
            if glob and not fnmatch.fnmatch(file.name, glob):
                continue
            try:
                if file.stat().st_size > self.max_file_bytes or _is_binary(file):
                    continue
                with file.open("r", encoding="utf-8", errors="replace") as fh:
                    for n, line in enumerate(fh, start=1):
                        if rx.search(line):
                            text = line.rstrip("\r\n")
                            if len(text) > 300:
                                text = text[:300] + "…"
                            results.append(f"{self.guard.display(file)}:{n}:{text}")
                            if len(results) >= max_results:
                                truncated = True
                                break
            except OSError:
                continue
            if truncated:
                break
        if not results:
            return "No results."
        if truncated:
            results.append(f"… stopped at {max_results} results (narrow pattern, path, or glob)")
        return "\n".join(results)

    def find_files(self, pattern: str, path: str | None = None, max_results: int = 200) -> str:
        root = self.guard.resolve(path)
        patterns = [pattern]
        if pattern.startswith("**/"):
            patterns.append(pattern[3:])
        results: list[str] = []
        for file in self._iter_files(root):
            rel = file.relative_to(root).as_posix() if root.is_dir() else file.name
            if any(fnmatch.fnmatch(rel, p) or fnmatch.fnmatch(file.name, p) for p in patterns):
                results.append(self.guard.display(file))
                if len(results) >= max_results:
                    results.append(f"… stopped at {max_results} results")
                    break
        return "\n".join(results) if results else "No files found."
