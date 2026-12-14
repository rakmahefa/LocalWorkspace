"""Ligne de commande : localworkspace init | serve | token | config."""

import argparse
import json
import signal
import sys
from dataclasses import asdict
from pathlib import Path
from urllib.parse import urlparse

from . import __version__, config as cfgmod


def _load_or_create(roots: list[str] | None) -> cfgmod.Config:
    cfg = cfgmod.load()
    if cfg is None:
        cfg = cfgmod.Config.new(roots or [str(Path.cwd())])
        path = cfgmod.save(cfg)
        print(f"Configuration créée : {path}", file=sys.stderr)
    return cfg


def _apply_overrides(cfg: cfgmod.Config, args: argparse.Namespace) -> cfgmod.Config:
    if getattr(args, "root", None):
        cfg.roots = [str(Path(r).expanduser().resolve()) for r in args.root]
    if getattr(args, "host", None):
        cfg.host = args.host
    if getattr(args, "port", None):
        cfg.port = args.port
    if getattr(args, "read_only", False):
        cfg.read_only = True
    if getattr(args, "allow_host", None):
        cfg.allowed_hosts = sorted(set(cfg.allowed_hosts) | set(args.allow_host))
    return cfg


def cmd_init(args: argparse.Namespace) -> int:
    existing = cfgmod.load()
    if existing and not args.force:
        print(f"Déjà initialisé ({cfgmod.config_path()}). Utilisez --force pour recréer.", file=sys.stderr)
        return 1
    cfg = cfgmod.Config.new(args.root or [str(Path.cwd())])
    _apply_overrides(cfg, args)
    path = cfgmod.save(cfg)
    print(f"Configuration écrite : {path}")
    print(f"Workspaces : {', '.join(cfg.roots)}")
    print(f"Jeton      : {cfg.token}")
    return 0


def _stop_tunnel_on_signals(tunnel) -> None:
    """Après son arrêt propre, uvicorn ré-émet le signal reçu et tue le processus avant tout
    `finally` : sans ce gestionnaire, le tunnel (donc l'URL publique) resterait actif."""

    def handler(signum, _frame):
        tunnel.stop()
        sys.exit(128 + signum)

    for name in ("SIGTERM", "SIGHUP"):
        sig = getattr(signal, name, None)
        if sig is not None:
            try:
                signal.signal(sig, handler)
            except (ValueError, OSError):
                pass


def cmd_serve(args: argparse.Namespace) -> int:
    cfg = _apply_overrides(_load_or_create(args.root), args)
    for root in cfg.roots:
        if not Path(root).is_dir():
            print(f"Erreur : le workspace {root} n'existe pas.", file=sys.stderr)
            return 2
    from .server import build_http_app, build_server

    if args.stdio:
        if args.tunnel or args.public_url:
            print("Erreur : --tunnel / --public-url sont incompatibles avec --stdio.", file=sys.stderr)
            return 2
        # stdout est réservé au protocole : tout message va sur stderr.
        print(f"LocalWorkspace {__version__} (stdio) — workspaces : {', '.join(cfg.roots)}", file=sys.stderr)
        build_server(cfg).run(transport="stdio")
        return 0

    import uvicorn

    tunnel = None
    public_url = None
    if args.tunnel:
        from .tunnel import TunnelError, start_tunnel

        print(f"Démarrage du tunnel {args.tunnel}…", file=sys.stderr)
        try:
            tunnel = start_tunnel(args.tunnel, cfg.port)
        except TunnelError as exc:
            print(f"Erreur tunnel : {exc}", file=sys.stderr)
            return 2
        public_url = tunnel.url
        _stop_tunnel_on_signals(tunnel)
    elif args.public_url:
        public_url = args.public_url.rstrip("/")
    if public_url:
        # En mémoire seulement : l'URL d'un tunnel éphémère ne doit pas être persistée.
        cfg.allowed_hosts = sorted(set(cfg.allowed_hosts) | {urlparse(public_url).netloc})

    app = build_http_app(cfg)
    mode = "LECTURE SEULE" if cfg.read_only else "lecture/écriture"
    print(
        f"\nLocalWorkspace {__version__} — {mode}\n"
        f"  Workspaces : {', '.join(cfg.roots)}\n"
        f"  Local      : http://{cfg.host}:{cfg.port}/mcp\n"
        f"  Audit      : {cfgmod.audit_path()}",
        file=sys.stderr,
    )
    if public_url:
        print(
            f"\n  Adresse publique : {public_url}\n"
            f"  À coller dans le chat (connecteur MCP) :\n\n"
            f"    {public_url}/mcp?token={cfg.token}\n\n"
            f"  ⚠  Cette URL contient le jeton et donne un accès complet à vos workspaces :\n"
            f"     ne la partagez pas. (`localworkspace token --rotate` pour l'invalider.)\n",
            file=sys.stderr,
        )
    else:
        print("  Jeton      : voir `localworkspace token`\n", file=sys.stderr)
    if cfg.host not in ("127.0.0.1", "localhost", "::1"):
        print("⚠  Le démon écoute hors de la machine locale : protégez le jeton.\n", file=sys.stderr)
    try:
        uvicorn.run(app, host=cfg.host, port=cfg.port, log_level="warning")
    finally:
        if tunnel:
            tunnel.stop()
    return 0


def cmd_token(args: argparse.Namespace) -> int:
    cfg = cfgmod.load()
    if cfg is None:
        print("Pas encore initialisé : lancez `localworkspace init`.", file=sys.stderr)
        return 1
    if args.rotate:
        import secrets

        cfg.token = secrets.token_urlsafe(32)
        cfgmod.save(cfg)
        print("Nouveau jeton généré (redémarrez le démon).", file=sys.stderr)
    print(cfg.token)
    return 0


def cmd_config(_: argparse.Namespace) -> int:
    cfg = cfgmod.load()
    if cfg is None:
        print("Pas encore initialisé.", file=sys.stderr)
        return 1
    data = asdict(cfg)
    data["token"] = data["token"][:6] + "…"
    print(json.dumps(data, indent=2, ensure_ascii=False))
    return 0


def build_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(
        prog="localworkspace",
        description="Donne aux assistants IA (MCP) un second environnement de travail : votre machine.",
    )
    p.add_argument("--version", action="version", version=f"localworkspace {__version__}")
    sub = p.add_subparsers(dest="command", required=True)

    def common(sp: argparse.ArgumentParser) -> None:
        sp.add_argument("-r", "--root", action="append", metavar="DOSSIER",
                        help="dossier de workspace (répétable ; le premier est le dossier par défaut)")  # fmt: skip
        sp.add_argument("--host", help="adresse d'écoute (défaut : 127.0.0.1)")
        sp.add_argument("--port", type=int, help="port d'écoute (défaut : 8765)")
        sp.add_argument("--read-only", action="store_true",
                        help="désactive écriture de fichiers et exécution de commandes")  # fmt: skip
        sp.add_argument("--allow-host", action="append", metavar="NOM",
                        help="nom d'hôte accepté en plus (ex. domaine de tunnel)")  # fmt: skip

    init = sub.add_parser("init", help="crée la configuration et le jeton d'accès")
    common(init)
    init.add_argument("--force", action="store_true", help="écrase une configuration existante")
    init.set_defaults(func=cmd_init)

    serve = sub.add_parser("serve", help="démarre le démon MCP")
    common(serve)
    serve.add_argument("--stdio", action="store_true",
                       help="mode stdio (pour les clients qui lancent eux-mêmes le serveur)")  # fmt: skip
    serve.add_argument("--tunnel", choices=["cloudflared", "ngrok"],
                       help="ouvre un tunnel public et affiche l'URL à donner à l'assistant")  # fmt: skip
    serve.add_argument("--public-url", metavar="URL",
                       help="URL publique d'un tunnel que vous gérez vous-même (ex. https://lw.mondomaine.fr)")  # fmt: skip
    serve.set_defaults(func=cmd_serve)

    token = sub.add_parser("token", help="affiche (ou renouvelle) le jeton d'accès")
    token.add_argument("--rotate", action="store_true")
    token.set_defaults(func=cmd_token)

    sub.add_parser("config", help="affiche la configuration").set_defaults(func=cmd_config)
    return p


def main(argv: list[str] | None = None) -> None:
    args = build_parser().parse_args(argv)
    try:
        sys.exit(args.func(args))
    except KeyboardInterrupt:
        sys.exit(130)
