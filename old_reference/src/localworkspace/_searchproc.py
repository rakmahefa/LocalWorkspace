"""Processus enfant de search_text : isolé pour pouvoir être tué si la regex ne termine pas."""

import json
import sys

from .security import PathGuard
from .workspace import Workspace


def main() -> None:
    req = json.loads(sys.stdin.buffer.read().decode("utf-8"))
    ws = Workspace(PathGuard(req["roots"]), req["max_file_bytes"])
    try:
        result = ws.search_text_inprocess(
            req["pattern"], req["path"], req["glob"], req["ignore_case"], req["max_results"]
        )
        reply = {"ok": result}
    except (PermissionError, ValueError) as exc:
        reply = {"error": type(exc).__name__, "message": str(exc)}
    sys.stdout.buffer.write(json.dumps(reply).encode("ascii"))


if __name__ == "__main__":
    main()
