"""Opérations sur les fichiers du workspace (lecture, écriture, édition, recherche)."""

from __future__ import annotations

import difflib
import fnmatch
import os
import re
import tempfile
from pathlib import Path

from .security import PathGuard

IGNORED_DIRS = {
    ".git", ".hg", ".svn", "node_modules", "__pycache__", ".venv", "venv",
    ".mypy_cache", ".pytest_cache", ".ruff_cache", ".tox", "target", "dist", "build",
    ".next", ".cache", ".idea", ".gradle",
}  # fmt: skip


def _is_binary(path: Path) -> bool:
    with path.open("rb") as fh:
        return b"\0" in fh.read(8192)


class Workspace:
    def __init__(self, guard: PathGuard, max_file_bytes: int = 2_000_000):
        self.guard = guard
        self.max_file_bytes = max_file_bytes

    # ------------------------------------------------------------------ lecture
    def list_directory(
        self, path: str | None = None, depth: int = 1, include_hidden: bool = False,
        max_entries: int = 300,
    ) -> str:  # fmt: skip
        root = self.guard.resolve(path)
        if not root.is_dir():
            raise NotADirectoryError(f"Pas un dossier : {self.guard.display(root)}")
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
                lines.append("  " * level + "[accès refusé]")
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
                        size = f"  ({entry.stat().st_size} o)"
                    except OSError:
                        pass
                lines.append("  " * level + entry.name + suffix + size)
                if is_dir and level < depth and entry.name not in IGNORED_DIRS:
                    walk(entry, level + 1)

        walk(root, 1)
        if truncated:
            lines.append(f"… liste tronquée à {max_entries} entrées (affinez path ou depth)")
        return "\n".join(lines)

    def read_file(
        self, path: str, offset: int = 1, limit: int = 2000, line_numbers: bool = True
    ) -> str:  # fmt: skip
        file = self.guard.resolve(path)
        if not file.is_file():
            raise FileNotFoundError(f"Fichier introuvable : {self.guard.display(file)}")
        if _is_binary(file):
            return f"{self.guard.display(file)} : fichier binaire ({file.stat().st_size} octets), non affiché."
        offset = max(1, offset)
        limit = max(1, min(limit, 10_000))
        out: list[str] = []
        more = False
        with file.open("r", encoding="utf-8", errors="replace", newline="") as fh:
            for n, line in enumerate(fh, start=1):
                if n < offset:
                    continue
                if n >= offset + limit:
                    more = True
                    break
                line = line.rstrip("\r\n")
                out.append(f"{n:>6}\t{line}" if line_numbers else line)
        if not out and offset > 1:
            return f"(le fichier a moins de {offset} lignes)"
        text = "\n".join(out)
        if more:
            text += f"\n… [suite disponible : offset={offset + limit}]"
        return text

    # ----------------------------------------------------------------- écriture
    def write_file(self, path: str, content: str, create_dirs: bool = True) -> str:
        file = self.guard.resolve(path)
        data = content.encode("utf-8")
        if len(data) > self.max_file_bytes:
            raise ValueError(f"Contenu trop volumineux ({len(data)} > {self.max_file_bytes} octets).")
        existed = file.exists()
        if file.is_dir():
            raise IsADirectoryError(f"{self.guard.display(file)} est un dossier.")
        if create_dirs:
            file.parent.mkdir(parents=True, exist_ok=True)
        self._atomic_write(file, data)
        verb = "modifié" if existed else "créé"
        return f"{self.guard.display(file)} {verb} ({len(data)} octets, {content.count(chr(10)) + 1} lignes)"

    def edit_file(
        self, path: str, old_string: str, new_string: str, replace_all: bool = False
    ) -> str:  # fmt: skip
        file = self.guard.resolve(path)
        if not file.is_file():
            raise FileNotFoundError(f"Fichier introuvable : {self.guard.display(file)}")
        if old_string == new_string:
            raise ValueError("old_string et new_string sont identiques.")
        if not old_string:
            raise ValueError("old_string ne doit pas être vide (utilisez write_file).")
        with file.open("r", encoding="utf-8", newline="") as fh:
            original = fh.read()
        old, new = old_string, new_string
        if "\r\n" in original and "\r\n" not in old:  # respecte les fins de ligne CRLF
            old, new = old.replace("\n", "\r\n"), new.replace("\n", "\r\n")
        count = original.count(old)
        if count == 0:
            raise ValueError(
                "old_string introuvable. Vérifiez l'indentation et les espaces exacts "
                "(relisez le fichier avec read_file)."
            )
        if count > 1 and not replace_all:
            raise ValueError(
                f"old_string apparaît {count} fois : ajoutez du contexte pour le rendre unique, "
                "ou utilisez replace_all=true."
            )
        updated = original.replace(old, new) if replace_all else original.replace(old, new, 1)
        self._atomic_write(file, updated.encode("utf-8"))
        diff = list(
            difflib.unified_diff(
                original.splitlines(), updated.splitlines(),
                self.guard.display(file), self.guard.display(file), lineterm="", n=2,
            )  # fmt: skip
        )
        shown = "\n".join(diff[:60]) + ("\n… (diff tronqué)" if len(diff) > 60 else "")
        return f"{count if replace_all else 1} remplacement(s) dans {self.guard.display(file)}\n{shown}"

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
                yield Path(dirpath) / name

    def search_text(
        self, pattern: str, path: str | None = None, glob: str | None = None,
        ignore_case: bool = False, max_results: int = 100,
    ) -> str:  # fmt: skip
        root = self.guard.resolve(path)
        try:
            rx = re.compile(pattern, re.IGNORECASE if ignore_case else 0)
        except re.error as exc:
            raise ValueError(f"Expression régulière invalide : {exc}") from None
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
            return "Aucun résultat."
        if truncated:
            results.append(f"… arrêté à {max_results} résultats (affinez pattern, path ou glob)")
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
                    results.append(f"… arrêté à {max_results} résultats")
                    break
        return "\n".join(results) if results else "Aucun fichier."
