# LocalWorkspace

**Le terminal et les fichiers de votre machine, accessibles à un assistant IA via MCP.**

[![CI](https://github.com/rakmahefa/LocalWorkspace/actions/workflows/ci.yml/badge.svg)](https://github.com/rakmahefa/LocalWorkspace/actions/workflows/ci.yml)

LocalWorkspace est un petit service local écrit en Python. Il permet à un client compatible
avec [MCP](https://modelcontextprotocol.io) de travailler dans les dossiers que vous choisissez,
sur votre propre machine.

```text
Client MCP / assistant IA  ── stdio ou HTTP ──▶  LocalWorkspace
                                                  ├─ fichiers des workspaces déclarés
                                                  ├─ commandes et processus
                                                  └─ journal des appels aux outils
```

Le client MCP fournit l’interface et ses propres règles. LocalWorkspace lui donne accès à un
environnement de travail local. **Ce service n’est ni un bac à sable pour les commandes, ni un
remplacement des règles de sécurité du client.**

## Choisir son parcours

| Votre situation | Parcours conseillé |
|---|---|
| Le client MCP tourne sur le même ordinateur | [Connexion locale en stdio](#client-sur-la-même-machine-stdio) |
| L’assistant est hébergé sur le web ou dans le cloud | [Exposition par tunnel HTTPS](#assistant-hébergé-sur-le-web-http) |
| Vous voulez seulement parcourir des fichiers | [Démarrage en lecture seule](#3-démarrage-rapide) |

---

## Guide utilisateur : installer et exposer un workspace

### 1. Installer LocalWorkspace

Prérequis : Python 3.10 ou plus récent et le SDK MCP 2.x (installé automatiquement). Depuis un
terminal, clonez le dépôt et installez le programme dans un environnement virtuel :

```bash
git clone https://github.com/rakmahefa/LocalWorkspace.git
cd LocalWorkspace
python3 -m venv .venv
source .venv/bin/activate
python -m pip install .
```

Sous Windows PowerShell :

```powershell
git clone https://github.com/rakmahefa/LocalWorkspace.git
cd LocalWorkspace
py -3 -m venv .venv
.\.venv\Scripts\Activate.ps1
python -m pip install .
```

Gardez cet environnement virtuel activé dans le terminal où vous lancez `localworkspace`.
Après l’installation, vous pouvez vous déplacer dans le dossier du projet à exposer :

Sur Arch Linux x86_64 avec Python 3.11 à 3.14, clonez le dépôt et construisez le paquet :

```bash
git clone https://github.com/rakmahefa/LocalWorkspace.git
cd LocalWorkspace
makepkg -si
```

Le paquet installe la commande `localworkspace` et crée son environnement Python isolé dans le
cache de l’utilisateur au premier lancement. Cette première exécution télécharge les dépendances
épinglées et vérifiées depuis PyPI ; les paquets Python du service ne sont donc pas installés
dans les chemins système gérés par Pacman. Une connexion Internet est nécessaire pour ce premier
lancement.

### 2. Choisir les dossiers accessibles

Dans le dossier du projet que vous souhaitez ouvrir à l’assistant :

```bash
cd ~/mes-projets/mon-app
localworkspace init
```

La commande crée `~/.localworkspace/config.json`, génère un jeton et choisit le dossier courant
comme workspace. Pour sélectionner plusieurs dossiers dès l’initialisation :

```bash
localworkspace init -r ~/projets/app -r ~/projets/lib
```

Sans initialisation préalable, `localworkspace serve` crée automatiquement la configuration
avec le dossier courant comme workspace.

### 3. Démarrage rapide

Pour vérifier d’abord l’accès en lecture seule :

```bash
localworkspace serve --read-only
```

Le mode lecture seule expose les outils de consultation, mais retire les outils d’écriture,
d’exécution de commandes et de gestion active des processus. Pour autoriser ces opérations :

```bash
localworkspace serve
```

Par défaut, le service écoute uniquement sur `127.0.0.1:8765`. Son endpoint MCP local est
`http://127.0.0.1:8765/mcp`. Laissez le processus actif pendant l’utilisation. Pour arrêter le
service, faites `Ctrl+C` dans son terminal.

Le jeton est affiché par `localworkspace init` et peut être relu avec :

```bash
localworkspace token
```

### 4. Relier un assistant hébergé sur le web

Un assistant exécuté dans le cloud ne peut pas joindre l’adresse locale `127.0.0.1`. Il faut
donc un tunnel HTTPS vers le service local. Par exemple, installez
[`cloudflared`](https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/downloads/),
puis lancez :

```bash
localworkspace serve --tunnel cloudflared
```

Pour démarrer en lecture seule avec le tunnel :

```bash
localworkspace serve --read-only --tunnel cloudflared
```

Le terminal affiche l’URL MCP complète, de la forme
`https://<nom>.trycloudflare.com/mcp?token=<jeton>`. Ajoutez cette adresse dans la configuration
du connecteur MCP de votre assistant. Si le connecteur accepte un en-tête d’authentification,
préférez l’URL sans jeton et configurez `Authorization: Bearer <jeton>` séparément.

Un quick tunnel Cloudflare fournit une adresse temporaire qui change au prochain démarrage.
Le terminal qui exécute LocalWorkspace doit rester ouvert. La prise en charge de ngrok est aussi
disponible avec `localworkspace serve --tunnel ngrok` ; ngrok doit être installé et configuré
avec son propre jeton. Pour un tunnel que vous gérez vous-même, `--public-url` indique son hôte
à LocalWorkspace, mais **ne crée pas le tunnel** :

```bash
localworkspace serve --public-url https://lw.example.net
```

### Configuration et commandes utiles

La configuration et le journal se trouvent dans `~/.localworkspace/`. Définissez
`LOCALWORKSPACE_HOME` pour déplacer ce répertoire.

| Commande | Effet |
|---|---|
| `localworkspace init` | Crée la configuration et le jeton ; le dossier courant devient le workspace par défaut |
| `localworkspace serve` | Démarre le service HTTP sur `127.0.0.1:8765` |
| `localworkspace serve -r ~/projets/a -r ~/projets/b` | Démarre avec ces racines pour cette exécution |
| `localworkspace serve --read-only` | N’expose pas les outils qui modifient ou exécutent |
| `localworkspace serve --host 127.0.0.1 --port 9000` | Change l’adresse ou le port d’écoute |
| `localworkspace token` | Affiche le jeton actuel |
| `localworkspace token --rotate` | Génère un nouveau jeton ; redémarrez ensuite le service |
| `localworkspace config` | Affiche la configuration en masquant le jeton |

Les principales options de configuration sont les racines, `host`, `port`, `read_only`, les
hôtes autorisés, les délais d’exécution et les limites de sortie et de taille des fichiers.

Valeurs par défaut dans `config.json` :

| Clé | Valeur par défaut |
|---|---|
| `roots` | Dossier courant lors de `init` |
| `host` / `port` | `127.0.0.1` / `8765` |
| `read_only` | `false` |
| `allowed_hosts` | aucun hôte supplémentaire |
| `default_timeout` / `max_timeout` | `120` / `1800` secondes |
| `max_output_chars` | `30000` caractères |
| `max_file_bytes` | `2000000` octets |

---

## Guide agent/client MCP : se connecter et utiliser les outils

Cette partie s’adresse au client MCP et à l’assistant qui utiliseront le service. Le client doit
prendre en charge l’un des transports configurés ci-dessous. Pour un assistant web, c’est
l’utilisateur qui démarre LocalWorkspace et fournit l’URL du tunnel dans les réglages du
connecteur MCP.

### Client sur la même machine (stdio)

Le client lance lui-même le processus LocalWorkspace. Exemple de configuration utilisé par
plusieurs clients MCP ; l’emplacement et le format du fichier de configuration dépendent du
client :

```json
{
  "mcpServers": {
    "localworkspace": {
      "command": "/chemin/vers/LocalWorkspace/.venv/bin/localworkspace",
      "args": ["serve", "--stdio", "-r", "/chemin/absolu/vers/mon-projet"]
    }
  }
}
```

Remplacez les deux chemins par des chemins absolus de votre machine. Sur Windows, le binaire de
l’environnement virtuel se trouve dans `.venv\Scripts\localworkspace.exe`. Un chemin absolu
évite de dépendre du `PATH` d’un client lancé depuis une application graphique. En stdio, le
client lance le processus localement et aucun jeton HTTP n’est utilisé ; ce mode ne rend pas un
ordinateur accessible à un assistant hébergé à distance. `--stdio` ne peut pas être utilisé
avec `--tunnel` ou `--public-url`.

### Assistant hébergé sur le web (HTTP)

Configurez l’endpoint MCP fourni par l’utilisateur. Un client situé sur la même machine peut
utiliser `http://127.0.0.1:8765/mcp`. Un client cloud doit utiliser l’URL HTTPS du tunnel, avec
le chemin `/mcp`.

Chaque requête HTTP vers MCP exige le jeton. Les méthodes acceptées sont :

- `Authorization: Bearer <jeton>` — méthode recommandée ;
- `X-LocalWorkspace-Token: <jeton>` ;
- `?token=<jeton>` dans l’URL, pour les clients qui ne prennent pas en charge les en-têtes.

Le paramètre de requête est moins sûr, car les URL peuvent être conservées dans l’historique ou
les journaux du client. L’endpoint `/health` est ouvert et ne donne pas accès aux outils. Le
transport HTTP est sans état et répond en JSON, sans flux SSE ; le client doit prendre en charge
MCP Streamable HTTP dans ce mode.

Avec un quick tunnel Cloudflare, évitez d’attendre une commande longue avec `run_command` :
Cloudflare peut interrompre une requête proxifiée après environ 100 secondes. Lancez plutôt la
commande avec `start_process`, puis récupérez sa sortie avec `read_process`.

### Première utilisation par l’assistant

Après la connexion :

1. Appelez `workspace_info` pour connaître le système, le mode actif et les racines autorisées.
2. Vérifiez les fichiers et le contexte avant toute modification.
3. En lecture seule, n’attendez pas les outils d’écriture ou d’exécution : ils ne sont pas
   exposés dans ce mode.
4. Pour les commandes longues, démarrez un processus avec `start_process`, puis suivez-le avec
   `read_process` ; arrêtez-le avec `stop_process` quand il n’est plus nécessaire.

### Outils MCP

| Outil | Usage |
|---|---|
| `workspace_info` | Système, utilisateur, racines, mode lecture seule et outils installés |
| `list_directory` | Liste un dossier d’un workspace |
| `read_file` | Lit un fichier texte par lignes |
| `search_text` | Recherche une expression régulière dans les fichiers |
| `find_files` | Recherche des fichiers par motif glob |
| `write_file` | Crée ou remplace un fichier complet |
| `edit_file` | Remplace une chaîne exacte dans un fichier et renvoie un diff |
| `run_command` | Exécute une commande shell avec délai maximal et sortie limitée |
| `start_process` | Démarre une commande longue en arrière-plan |
| `read_process` | Lit la sortie d’un processus géré |
| `send_process_input` | Envoie une entrée à un processus géré |
| `stop_process` | Arrête un processus géré et ses descendants |
| `list_processes` | Liste les processus démarrés par l’outil |

Les chemins transmis aux outils de fichiers sont limités aux racines déclarées, y compris après
résolution des liens symboliques. `cwd` pour `run_command` est également limité à ces racines.
Cela ne limite cependant pas ce que la commande shell peut lire ou modifier avec les droits du
compte utilisateur.

---

## Sécurité et limites

- Le service écoute sur la boucle locale par défaut ; les requêtes MCP HTTP exigent le jeton.
- Un tunnel rend le service joignable depuis Internet. Toute personne qui obtient l’URL contenant
  le jeton, ou le jeton lui-même, peut appeler les outils accessibles.
- Les outils de fichiers sont confinés aux workspaces. Les commandes shell s’exécutent avec les
  droits du compte utilisateur et ne sont pas confinées à ces dossiers.
- `--read-only` retire les outils qui modifient des fichiers, exécutent des commandes ou pilotent
  un processus. Ce mode ne constitue pas un bac à sable système.
- Le journal `~/.localworkspace/audit.jsonl` consigne les appels aux outils et certains
  paramètres, notamment les commandes lancées. Évitez d’inclure des secrets dans les commandes
  ou les entrées envoyées aux processus.
- Pour révoquer un jeton exposé, lancez `localworkspace token --rotate`, puis redémarrez le
  service et mettez à jour le connecteur MCP.

## Dépannage rapide

| Symptôme | Vérification |
|---|---|
| Réponse HTTP `401` | Jeton absent ou incorrect ; vérifiez l’en-tête ou l’URL configurée |
| Le connecteur cloud n’atteint pas l’endpoint | `127.0.0.1` n’est accessible que localement ; démarrez un tunnel HTTPS |
| Le tunnel ne démarre pas | Vérifiez que `cloudflared` ou `ngrok` est installé et accessible dans le `PATH` |
| Hôte refusé derrière un tunnel personnel | Passez son URL à `--public-url` pour autoriser son nom d’hôte |
| Les outils d’écriture n’apparaissent pas | Le service a probablement été lancé avec `--read-only` |

L’endpoint `http://127.0.0.1:8765/health` permet de vérifier localement que le service répond.

## Développement et paquet Arch Linux

Depuis la racine du dépôt :

```bash
python -m pip install -e ".[dev]"
pytest
```

La CI exécute les tests sous Python 3.10 à 3.14, vérifie le verrou Arch sous Python 3.11, puis
construit le paquet Arch Linux pour Python 3.14, l’installe avec Pacman et vérifie le démarrage de
la commande dans un environnement vierge. Pour récupérer le paquet, ouvrez
[les exécutions GitHub Actions](https://github.com/rakmahefa/LocalWorkspace/actions/workflows/ci.yml),
choisissez un run réussi, puis téléchargez l’artefact **nightly package**. Cet artefact est
temporaire et suit les dernières modifications du dépôt.

## Licence

MIT — voir [LICENSE](LICENSE).
