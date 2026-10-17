# 07 · Conçu pour être piloté (agents, scripts, tests)

> Tout ce qu'une personne fait avec la souris et le clavier, un programme peut le faire par
> les mêmes commandes : en ligne de commande, par un canal JSON local protégé par une clé, ou
> par MCP. Et il peut **vérifier** son travail sans capture d'écran.

## Pourquoi

- **Les agents de développement** testent ce qu'ils construisent : ils ouvrent l'application,
  envoient des commandes, inspectent le document, prennent une capture, comparent.
- **Les agents utilisateurs** (un assistant qui rédige, relit, met en forme) pilotent le
  logiciel au lieu de générer des fichiers à l'aveugle.
- **Les scripts et l'intégration continue** automatisent conversions et vérifications.
- C'est une fonctionnalité **au-delà** de la plupart des logiciels de référence (qui n'offrent
  qu'un langage de macros interne).

## Quatre portes d'entrée, un seul vocabulaire

| Porte | Pour | Code |
|---|---|---|
| **CLI** `{{app}}-cli` | scripts, conversions, mesure de parité | [`templates/06-app-cli.md`](../templates/06-app-cli.md) |
| **Canal de contrôle** `--control PORT` | piloter la fenêtre ouverte (ou une session sans fenêtre) en JSON ligne à ligne | [`templates/05-crate-agent.md`](../templates/05-crate-agent.md) (`control.rs`) |
| **MCP** `{{app}}-cli mcp` | les agents IA (Claude, etc.) | `mcp.rs` |
| **Tests** | les tests appellent `Session::run` comme les autres | `tests.rs` |

Les trois premières passent par une fonction pure, `protocol::handle(&mut Session, &Value) -> Value` :
on la teste sans réseau, et la fenêtre la réutilise pour son propre canal.

### La CLI

```sh
{{app}}-cli commands                                   # toutes les commandes (JSON)
{{app}}-cli run --sample --cmd 'select.text={"text":"Studio"}' --cmd format.bold --save out.{{app}}
{{app}}-cli convert in.txt out.{{app}}
{{app}}-cli inspect out.{{app}}
{{app}}-cli parity --markdown
```

Règles : codes de sortie distincts (0 succès, 1 échec, 2 usage) ; l'erreur nomme l'étape
(« step 3 (format.bold): not available: select some text first ») ; les chemins sont des
`OsString` (un nom de fichier non Unicode ne fait pas planter).

### Le canal de contrôle

```json
{"id": 1, "key": "…", "method": "engine.execute", "params": {"command": "text.insert", "params": {"text": "Hello"}}}
{"id": 1, "ok": true, "result": {"caret": {"block": 0, "off": 5}}}
```

- Écoute sur `127.0.0.1` **seulement**.
- **Clé de 256 bits** aléatoire, écrite dans `<profil>/control-key.local-<port>` (mode 0600),
  supprimée à la fermeture ; envoyée avec chaque requête ou une fois par connexion (`auth`).
  Comparaison en temps constant.
- **Défenses** : ligne ≤ 1 Mio, 30 s pour s'authentifier, connexion fermée sur JSON invalide
  (une requête HTTP envoyée au port par une page web ne peut rien exécuter).
- **Méthodes** : `engine.execute`, `engine.batch`, `engine.commands`, `engine.parity`,
  `document.inspect`, et tout identifiant de commande directement (`{"method": "format.bold"}`).
- Dans la fenêtre : les requêtes arrivent par un canal (`ControlRequest`) et sont traitées sur
  le fil de l'interface (`App::logic`), qui ajoute ses méthodes `ui.*` : `ui.click`, `ui.key`,
  `ui.text`, `ui.screenshot`, `ui.inspect` (état de l'interface, rectangles à l'écran)…

### MCP

```sh
claude mcp add {{app}} -- {{app}}-cli mcp --read-root ~/work --write-root ~/work/out --author "Claude (copyedit)"
```

Outils : `list_commands`, `execute`, `batch`, `get_text`, `inspect_document`,
`open_document`, `save_document` (et, connecté à une fenêtre : `screenshot`, `click`, `key`).
Une erreur d'outil est un **résultat** avec `isError: true` et un message lisible : l'agent le
lit et se corrige, au lieu de voir une erreur de protocole.

Le serveur donne des **instructions** dès `initialize` (« list_commands, then execute or batch;
check your work with inspect_document; a failed command changes nothing »). Les `example` des
commandes sont la meilleure documentation pour un agent : ils sont garantis fonctionnels par un
test.

## Confiner un agent

Un agent ne doit lire et écrire que ce qu'on lui confie :

- `--read-root DIR` / `--write-root DIR` : tout fichier lu doit être sous la racine de
  lecture, tout fichier écrit sous la racine d'écriture ; une racine absente n'accorde **rien**.
- Les chemins sont rendus absolus puis **canoniques** (liens suivis) avant comparaison, par
  composants entiers (`/work2/x` n'est pas sous `/work`) ; pour un fichier qui n'existe pas
  encore, son dossier doit exister et le nom doit être simple (pas de `..`).
- Un refus est une erreur ordinaire, lisible : « file access refused: outside the write root
  /work/out: /etc/x ».
- C'est possible **parce que** seul `engine::io` touche au disque (testé) : la vérification
  est en un seul endroit.
- Limite assumée : un chemin vérifié puis ouvert laisse une fenêtre de course à un autre
  programme qui changerait un lien entre-temps ; le confinement garde l'agent dans ses
  fichiers, il ne protège pas contre un logiciel malveillant local.

## Vérifier sans capture d'écran

`document.inspect` renvoie la structure (blocs, types, mise en forme, sélection, liste
d'annulation, état modifié). Un agent qui a mis un titre en gras vérifie
`blocks[0].bold == true` au lieu d'interpréter des pixels. Les captures servent à l'interface
et à la mise en page, pas à l'état.

## Captures sans écran

Pour l'interface, un exemple « sans tête » (WordCraft : `ui_shot`) rend toute la fenêtre hors
écran (egui_kittest + wgpu) à partir d'un script JSON ligne à ligne : requêtes de contrôle,
`{"shot": "/tmp/x.png"}`. Avantages : ne vole pas le focus de la machine partagée, marche
écran verrouillé, reproductible, utilisable en CI. **Règle : pour tout travail d'interface,
regarder le résultat** (et le comparer côte à côte avec la référence).

## Nommer l'agent

Les modifications suivies et les commentaires portent un auteur : un agent lance la session
avec `--author "Nom (rôle)"` pour que les relecteurs distinguent ses modifications de celles
des personnes.

## Liste de contrôle

- [ ] Toute nouvelle capacité est une commande (donc disponible en CLI, contrôle, MCP).
- [ ] Les erreurs sont actionnables par un agent.
- [ ] `document.inspect` expose ce qu'il faut pour vérifier la nouvelle fonctionnalité.
- [ ] Le canal de contrôle n'écoute que sur la boucle locale, avec clé.
- [ ] Les nouvelles méthodes sont dans `docs/control-protocol.md` / `docs/mcp.md`.
