# LocalWorkspace

**Un second environnement de travail pour vos assistants IA : votre propre machine.**

LocalWorkspace est un outil open source, écrit en Python et basé sur le protocole
[MCP](https://modelcontextprotocol.io). C'est un petit programme local (un *daemon*) qui expose
le **terminal** et le **workspace** de l'utilisateur aux assistants IA, au lieu de les laisser
travailler uniquement dans un environnement distant.

```
 ┌──────────────────┐    MCP (HTTP ou stdio)    ┌──────────────────────────┐
 │ Assistant IA     │ ────────────────────────▶ │  LocalWorkspace (daemon) │
 │ (ChatGPT, Z.ai,  │   jeton d'accès           │  ├─ terminal / processus │
 │  tout client MCP)│ ◀──────────────────────── │  ├─ fichiers du workspace│
 └──────────────────┘                           │  └─ journal d'audit      │
   garde ses propres outils,                    └──────────────────────────┘
   capacités et règles de sécurité                 votre machine, vos projets
```

## Principe

Les assistants IA ont déjà leurs outils, leurs capacités et leurs mécanismes de sécurité.
LocalWorkspace **ne cherche pas à les reproduire** : il leur fournit simplement un *second*
environnement de travail, directement relié à votre machine.

L'IA utilise son propre savoir-faire dans votre terminal local : elle accède à vos projets,
modifie les fichiers, compile et teste vos logiciels, tout en conservant ses règles et ses
restrictions. LocalWorkspace est **indépendant des fournisseurs d'IA** : il fonctionne avec
ChatGPT, Z.ai et tout autre client compatible MCP.

---

## Pour les agents IA web : se connecter et utiliser

Cette section s'adresse à un assistant IA (ChatGPT, Z.ai, tout client MCP) qui doit se
connecter à un LocalWorkspace exposé par un utilisateur et l'utiliser.

### Se connecter

Trois modes de connexion sont possibles. Le jeton d'accès est obligatoire sur chaque requête.

**1. Client qui lance lui-même le serveur (stdio)** — le client démarre le démon :

```json
{
  "mcpServers": {
    "localworkspace": {
      "command": "localworkspace",
      "args": ["serve", "--stdio", "-r", "/chemin/vers/mon-projet"]
    }
  }
}
```

**2. Client qui se connecte à une URL (HTTP)** — le démon tourne déjà :

- URL : `http://127.0.0.1:8765/mcp`
- Jeton envoyé de l'une des façons suivantes :
  - `Authorization: Bearer <jeton>` (recommandé) ;
  - `X-LocalWorkspace-Token: <jeton>` ;
  - `?token=<jeton>` dans l'URL (pour les clients qui ne savent pas envoyer d'en-têtes ;
    moins sûr : une URL peut être journalisée).

**3. Chat web / assistant hébergé dans le cloud (tunnel)** — le démon expose une URL publique :

L'utilisateur démarre avec `localworkspace serve --tunnel cloudflared` et obtient une URL du
type `https://quiet-river-1234.trycloudflare.com`. L'agent se connecte à
`https://quiet-river-1234.trycloudflare.com/mcp?token=<jeton>` (ou avec l'en-tête
`Authorization` si le client le permet).

À savoir pour l'agent :

- L'URL et le jeton sont des secrets : quiconque les connaît peut lire, écrire et exécuter
  des commandes dans les workspaces.
- Le mode HTTP répond en JSON simple, sans SSE ni session : le démon reste utilisable après
  un redémarrage.
- En mode `--read-only`, les outils qui modifient quoi que ce soit sont absents.

### Outils disponibles

| Outil | Rôle |
|---|---|
| `workspace_info` | OS, shell, racines du workspace, mode, outils installés (git, node, cargo…) |
| `list_directory` | Arborescence d'un dossier (profondeur réglable) |
| `read_file` | Lecture avec numéros de ligne, `offset` / `limit` |
| `search_text` | Recherche par expression régulière dans le contenu |
| `find_files` | Recherche de fichiers par motif glob |
| `write_file` | Création / remplacement complet (écriture atomique) |
| `edit_file` | Remplacement exact et unique, renvoie un diff |
| `run_command` | Commande shell avec timeout dur, sortie fusionnée stdout+stderr |
| `start_process` · `read_process` · `send_process_input` · `stop_process` · `list_processes` | Processus de longue durée (serveur de dev, watcher, REPL) |

### Utilisation

- Les chemins de fichiers sont confinés aux workspaces déclarés : tout chemin hors de ces
  racines (y compris via `..` ou un lien symbolique) est refusé.
- `run_command` exécute un vrai shell avec les droits de l'utilisateur : le dossier de
  travail est confiné au workspace, mais une commande peut lire ou modifier tout ce que le
  compte peut atteindre.
- Les sorties sont tronquées au-delà de `max_output_chars` (défaut 30 000 caractères) ;
  les processus bloqués sont tués avec leurs descendants.
- `stdin` est fermé et `GIT_TERMINAL_PROMPT=0` : aucun prompt interactif n'est possible.
- Chaque appel est consigné dans le journal d'audit `~/.localworkspace/audit.jsonl`.

---

## Pour les utilisateurs : exposer son local workspace

Cette section s'adresse à la personne qui installe et lance LocalWorkspace pour mettre son
terminal et ses fichiers à disposition d'un assistant IA.

### Installation

Python 3.10 ou plus récent.

```bash
pip install .            # depuis ce dossier (ou : pipx install .)
# pour développer :  pip install -e ".[dev]"
```

### Démarrage rapide

```bash
cd ~/mes-projets/mon-app
localworkspace init            # crée ~/.localworkspace/config.json et un jeton secret
localworkspace serve           # écoute sur http://127.0.0.1:8765/mcp
```

Sans `init`, `serve` initialise automatiquement la configuration avec le dossier courant
comme workspace. Autres commandes :

```bash
localworkspace token            # affiche le jeton (--rotate pour le renouveler)
localworkspace config           # affiche la configuration
localworkspace serve -r ~/projets/a -r ~/projets/b   # plusieurs workspaces (le 1er est le défaut)
localworkspace serve --read-only                     # lecture seule : ni écriture, ni commandes
```

### Exposer à un chat web (tunnel)

Un service cloud ne peut pas joindre `127.0.0.1`. LocalWorkspace sait ouvrir lui-même un
tunnel public et vous donner l'adresse à fournir au chat :

```bash
# 1. installer cloudflared une fois (gratuit, sans compte)
#    macOS : brew install cloudflared      Windows : winget install Cloudflare.cloudflared
#    Linux : https://github.com/cloudflare/cloudflared/releases

# 2. lancer le démon avec un tunnel
localworkspace serve --tunnel cloudflared
```

Le démon affiche alors :

```
  Adresse publique : https://quiet-river-1234.trycloudflare.com
  À coller dans le chat (connecteur MCP) :

    https://quiet-river-1234.trycloudflare.com/mcp?token=<votre-jeton>
```

Collez cette URL dans les réglages « connecteur / serveur MCP personnalisé » du chat. Le
jeton est dans l'URL parce que beaucoup de clients web n'acceptent pas d'en-têtes
personnalisés ; si le vôtre permet d'envoyer `Authorization: Bearer <jeton>`, préférez
l'URL sans `?token=`.

À savoir :

- **L'URL change à chaque démarrage** avec un « quick tunnel » Cloudflare : il faut la
  remettre à jour dans le chat. Pour une adresse stable, utilisez un tunnel nommé
  Cloudflare (avec votre domaine), un domaine statique ngrok ou Tailscale Funnel, puis
  déclarez-la : `localworkspace serve --public-url https://lw.mondomaine.fr`
- **ngrok** : `localworkspace serve --tunnel ngrok` (nécessite un compte et
  `ngrok config add-authtoken`). Ce mode n'a pas encore été essayé avec un vrai ngrok.
- Le mode HTTP répond en JSON simple, sans SSE ni session : les quick tunnels Cloudflare ne
  gèrent pas le streaming SSE, et le démon reste utilisable après un redémarrage.
- **L'URL complète est un secret.** Quiconque la connaît peut lire, écrire et exécuter des
  commandes dans vos workspaces. `localworkspace token --rotate` puis redémarrage
  l'invalide.
- Le tunnel est arrêté automatiquement avec le démon (Ctrl+C, SIGTERM, fermeture du
  terminal).

### Sécurité : ce que LocalWorkspace garantit… et ce qu'il ne garantit pas

L'esprit du projet est de laisser l'IA appliquer **ses propres règles**. LocalWorkspace
ajoute néanmoins des garde-fous côté machine :

- **Local par défaut** : écoute sur `127.0.0.1` uniquement ; en-têtes `Host` vérifiés
  (protection contre le *DNS rebinding*) : seul l'hôte du tunnel est ajouté, et seulement
  en mémoire.
- **Jeton obligatoire** sur chaque requête (comparaison en temps constant), stocké en
  `chmod 600`.
- **Confinement des fichiers** : les outils de fichiers refusent tout chemin hors des
  workspaces déclarés, y compris via `..` ou un lien symbolique.
- **Mode lecture seule** (`--read-only`).
- **Journal d'audit** : chaque appel est consigné dans `~/.localworkspace/audit.jsonl`.
- **Timeouts durs** : un processus bloqué est tué avec tous ses descendants ; sorties
  tronquées.
- **Pas de prompt interactif** : `stdin` fermé, `GIT_TERMINAL_PROMPT=0`.

**Limite importante** : `run_command` exécute un vrai shell avec **vos droits**. Le dossier
de travail est confiné au workspace, mais une commande peut, par nature, lire ou modifier
tout ce que votre compte peut atteindre. Ne confiez cet accès qu'à des assistants et des
sessions en lesquels vous avez confiance.

### Configuration

`~/.localworkspace/config.json` (dossier modifiable avec la variable `LOCALWORKSPACE_HOME`) :

| Clé | Défaut | Description |
|---|---|---|
| `token` | généré | Jeton d'accès |
| `roots` | dossier courant à l'init | Workspaces autorisés (le premier est le défaut) |
| `host` / `port` | `127.0.0.1` / `8765` | Adresse d'écoute |
| `read_only` | `false` | Désactive écriture et commandes |
| `allowed_hosts` | `[]` | Noms d'hôte supplémentaires acceptés (tunnels) |
| `default_timeout` / `max_timeout` | `120` / `1800` s | Timeout des commandes |
| `max_output_chars` | `30000` | Taille max de sortie renvoyée à l'IA |
| `max_file_bytes` | `2000000` | Taille max d'un fichier lu/écrit |

### Développement

```bash
pip install -e ".[dev]"
pytest
```

Structure :

```
src/localworkspace/
├── cli.py         # init · serve · token · config
├── server.py      # serveur MCP : déclaration des outils, app HTTP
├── terminal.py    # run_command + processus d'arrière-plan
├── tunnel.py      # tunnel public (cloudflared, ngrok)
├── workspace.py   # lecture / écriture / édition / recherche de fichiers
├── security.py    # PathGuard (confinement) + middleware d'authentification
├── audit.py       # journal d'audit JSONL
└── config.py      # configuration persistante
```

Compatible avec les SDK `mcp` 1.x et 2.x. Testé sous Linux ; le support Windows et macOS est
prévu dans le code mais pas encore validé.

### Feuille de route

- Authentification OAuth pour les clients cloud qui l'exigent
- Politiques de commandes (liste d'autorisations / d'interdictions) et confirmations
- Terminal interactif complet (PTY)
- Tests et packaging Windows / macOS

### Licence

MIT — voir [LICENSE](LICENSE).