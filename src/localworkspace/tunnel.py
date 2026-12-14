"""Tunnel public (Cloudflare / ngrok) pour joindre le démon depuis un assistant hébergé."""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import threading
import time
from collections import deque
from dataclasses import dataclass
from typing import Callable
from urllib.parse import urlparse


class TunnelError(RuntimeError):
    pass


@dataclass(frozen=True)
class Provider:
    binary: str
    args: Callable[[int], list[str]]
    url_re: re.Pattern  # le groupe 1 contient l'URL publique
    line_must_contain: str | None = None
    install_hint: str = ""


PROVIDERS: dict[str, Provider] = {
    "cloudflared": Provider(
        binary="cloudflared",
        args=lambda port: ["tunnel", "--no-autoupdate", "--url", f"http://127.0.0.1:{port}"],
        # api.trycloudflare.com apparaît dans les messages d'erreur : ce n'est pas notre tunnel.
        url_re=re.compile(r"(https://(?!api\.)[a-z0-9-]+\.trycloudflare\.com)"),
        install_hint=(
            "Installez cloudflared :\n"
            "  macOS   : brew install cloudflared\n"
            "  Windows : winget install Cloudflare.cloudflared\n"
            "  Linux   : https://github.com/cloudflare/cloudflared/releases"
        ),
    ),
    "ngrok": Provider(
        binary="ngrok",
        args=lambda port: ["http", str(port), "--log=stdout", "--log-format=logfmt"],
        url_re=re.compile(r'url=(https://[^\s"]+)'),
        line_must_contain="started tunnel",
        install_hint=(
            "Installez ngrok (https://ngrok.com/download) puis configurez votre jeton :\n"
            "  ngrok config add-authtoken <votre-jeton>"
        ),
    ),
}


class Tunnel:
    def __init__(self, proc: subprocess.Popen, url: str):
        self._proc = proc
        self.url = url.rstrip("/")
        self.host = urlparse(self.url).netloc

    def stop(self) -> None:
        if self._proc.poll() is not None:
            return
        self._proc.terminate()
        try:
            self._proc.wait(5)
        except subprocess.TimeoutExpired:
            self._proc.kill()


def extract_url(provider: Provider, line: str) -> str | None:
    if provider.line_must_contain and provider.line_must_contain not in line:
        return None
    match = provider.url_re.search(line)
    return match.group(1) if match else None


def start_tunnel(
    name: str, port: int, timeout: float = 30.0, command: list[str] | None = None
) -> Tunnel:
    """Lance le tunnel et attend que son URL publique apparaisse dans sa sortie.

    ``command`` remplace la commande réelle (tests).
    """
    try:
        provider = PROVIDERS[name]
    except KeyError:
        raise TunnelError(f"Tunnel inconnu : {name!r} (choix : {', '.join(PROVIDERS)})") from None
    if command is None:
        exe = shutil.which(provider.binary)
        if not exe:
            raise TunnelError(f"« {provider.binary} » est introuvable dans le PATH.\n{provider.install_hint}")
        command = [exe, *provider.args(port)]

    kwargs: dict = {}
    if os.name == "posix":
        kwargs["start_new_session"] = True  # Ctrl+C : c'est nous qui arrêtons le tunnel
    else:
        kwargs["creationflags"] = subprocess.CREATE_NEW_PROCESS_GROUP  # type: ignore[attr-defined]
    proc = subprocess.Popen(
        command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        text=True, encoding="utf-8", errors="replace", bufsize=1, **kwargs,
    )  # fmt: skip

    tail: deque[str] = deque(maxlen=15)
    found = threading.Event()
    result: list[str] = []

    def drain() -> None:  # lit en continu pour ne jamais bloquer le tunnel sur un tube plein
        assert proc.stdout is not None
        for line in proc.stdout:
            tail.append(line.rstrip())
            if not found.is_set() and (url := extract_url(provider, line)):
                result.append(url)
                found.set()

    threading.Thread(target=drain, daemon=True).start()

    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if found.wait(0.1):
            return Tunnel(proc, result[0])
        if proc.poll() is not None:
            if found.wait(0.5):  # laisse le lecteur finir
                return Tunnel(proc, result[0])
            raise TunnelError(f"Le tunnel s'est arrêté (code {proc.returncode}).\n" + "\n".join(tail))
    Tunnel(proc, "http://x").stop()
    raise TunnelError(f"Aucune URL publique après {timeout:.0f}s.\n" + "\n".join(tail))
