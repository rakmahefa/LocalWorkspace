"""Garde-fous : authentification par jeton et confinement des chemins aux workspaces."""

from __future__ import annotations

import hmac
from pathlib import Path
from urllib.parse import parse_qs

from starlette.responses import JSONResponse


class PathGuard:
    """Résout les chemins et refuse tout ce qui sort des racines autorisées.

    Les liens symboliques sont résolus avant la vérification : un lien pointant
    hors du workspace est donc refusé.
    """

    def __init__(self, roots: list[str]):
        if not roots:
            raise ValueError("Au moins une racine de workspace est nécessaire.")
        self.roots = [Path(r).expanduser().resolve() for r in roots]

    @property
    def default_root(self) -> Path:
        return self.roots[0]

    def contains(self, path: Path) -> bool:
        return any(path == root or root in path.parents for root in self.roots)

    def resolve(self, path: str | None = None) -> Path:
        candidate = Path(path).expanduser() if path else self.default_root
        if not candidate.is_absolute():
            candidate = self.default_root / candidate
        resolved = candidate.resolve()
        if not self.contains(resolved):
            allowed = ", ".join(str(r) for r in self.roots)
            raise PermissionError(
                f"Chemin hors des workspaces autorisés : {resolved} (autorisés : {allowed})"
            )
        return resolved

    def display(self, path: Path) -> str:
        """Chemin lisible, relatif à la racine qui le contient quand c'est possible."""
        for root in self.roots:
            if path == root:
                return "."
            if root in path.parents:
                return str(path.relative_to(root))
        return str(path)


class AuthMiddleware:
    """Middleware ASGI : exige le jeton sur toutes les requêtes HTTP (sauf /health).

    Le jeton est accepté via ``Authorization: Bearer``, l'en-tête
    ``X-LocalWorkspace-Token`` ou, pour les clients qui ne savent pas envoyer
    d'en-têtes, le paramètre ``?token=`` (moins sûr : l'URL peut être journalisée).
    """

    def __init__(self, app, token: str):
        self.app = app
        self._token = token.encode()

    def _extract(self, scope) -> str | None:
        headers = {k.decode("latin-1").lower(): v.decode("latin-1") for k, v in scope["headers"]}
        auth = headers.get("authorization", "")
        if auth.lower().startswith("bearer "):
            return auth[7:].strip()
        if "x-localworkspace-token" in headers:
            return headers["x-localworkspace-token"].strip()
        query = parse_qs(scope.get("query_string", b"").decode("latin-1"))
        values = query.get("token")
        return values[0] if values else None

    def _authorized(self, scope) -> bool:
        supplied = self._extract(scope)
        return supplied is not None and hmac.compare_digest(supplied.encode(), self._token)

    async def __call__(self, scope, receive, send):
        if scope["type"] != "http":  # lifespan, websocket…
            await self.app(scope, receive, send)
            return
        if scope["path"] == "/health":
            await JSONResponse({"status": "ok", "service": "localworkspace"})(scope, receive, send)
            return
        if not self._authorized(scope):
            response = JSONResponse(
                {"error": "unauthorized"},
                status_code=401,
                headers={"WWW-Authenticate": 'Bearer realm="localworkspace"'},
            )
            await response(scope, receive, send)
            return
        await self.app(scope, receive, send)
