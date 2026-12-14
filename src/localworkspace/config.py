"""Configuration persistante du démon (~/.localworkspace/config.json)."""

from __future__ import annotations

import json
import os
import secrets
from dataclasses import asdict, dataclass, field, fields
from pathlib import Path


def config_dir() -> Path:
    return Path(os.environ.get("LOCALWORKSPACE_HOME") or (Path.home() / ".localworkspace"))


def config_path() -> Path:
    return config_dir() / "config.json"


def audit_path() -> Path:
    return config_dir() / "audit.jsonl"


@dataclass
class Config:
    token: str
    roots: list[str] = field(default_factory=list)
    host: str = "127.0.0.1"
    port: int = 8765
    read_only: bool = False
    # Noms d'hôte supplémentaires acceptés (ex. un tunnel : "abc.trycloudflare.com").
    allowed_hosts: list[str] = field(default_factory=list)
    default_timeout: int = 120
    max_timeout: int = 1800
    max_output_chars: int = 30_000
    max_file_bytes: int = 2_000_000

    @classmethod
    def new(cls, roots: list[str]) -> "Config":
        return cls(
            token=secrets.token_urlsafe(32),
            roots=[str(Path(r).expanduser().resolve()) for r in roots],
        )


def load() -> Config | None:
    path = config_path()
    if not path.exists():
        return None
    data = json.loads(path.read_text("utf-8"))
    known = {f.name for f in fields(Config)}
    return Config(**{k: v for k, v in data.items() if k in known})


def save(cfg: Config) -> Path:
    directory = config_dir()
    directory.mkdir(parents=True, exist_ok=True)
    try:
        os.chmod(directory, 0o700)
    except OSError:
        pass
    path = config_path()
    path.write_text(json.dumps(asdict(cfg), indent=2), "utf-8")
    try:
        os.chmod(path, 0o600)  # le jeton est un secret
    except OSError:
        pass
    return path
