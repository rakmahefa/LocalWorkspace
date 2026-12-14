"""Journal d'audit : une ligne JSON par appel d'outil, consultable par l'utilisateur."""

from __future__ import annotations

import json
import time
from typing import Any

from .config import audit_path

_MAX_FIELD = 500


def _clip(value: Any) -> Any:
    if isinstance(value, str) and len(value) > _MAX_FIELD:
        return value[:_MAX_FIELD] + f"…[+{len(value) - _MAX_FIELD} car.]"
    return value


def log(tool: str, **fields: Any) -> None:
    entry = {"ts": time.strftime("%Y-%m-%dT%H:%M:%S%z"), "tool": tool}
    entry.update({k: _clip(v) for k, v in fields.items()})
    try:
        path = audit_path()
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open("a", encoding="utf-8") as fh:
            fh.write(json.dumps(entry, ensure_ascii=False) + "\n")
    except OSError:
        pass  # l'audit ne doit jamais casser un outil
