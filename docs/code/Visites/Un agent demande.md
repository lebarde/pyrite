---
tags: [visite]
english: "[[An agent asks]]"
---
*Ajoute du lait à ma liste.* Cette fois, personne ne clique et personne ne tape : vous l'avez dit à un agent d'IA, et c'est lui qui parle à Pyrite. Il n'a ni yeux ni souris, et il se trompe. Cette visite suit sa demande, et regarde deux choses : comment un programme s'y retrouve dans Pyrite sans le connaître, et ce qui l'empêche de faire des dégâts. [In English](../Visits/An%20agent%20asks.md).

```mermaid
sequenceDiagram
actor Agent
participant P as Protocole (agent)
participant S as Session (engine)
Agent->>P: text.insert, avec txt = lait
P->>S: lance text.insert
S-->>P: paramètre txt inconnu, acceptés : text, autoPair
P-->>Agent: une erreur, avec des mots
Agent->>P: text.insert, avec text = lait
P->>S: lance text.insert
S-->>Agent: c'est fait
```

## 1. Deux portes sur la rue

La crate `agent` a deux entrées :

- [`serve_stdio`](https://github.com/lebarde/pyrite/blob/main/crates/agent/src/mcp.rs) : Pyrite sans fenêtre, démarré par l'agent lui-même. Ils s'écrivent par l'entrée et la sortie standard, une ligne de JSON par message, selon MCP, une convention commune aux agents.
- [`serve`](https://github.com/lebarde/pyrite/blob/main/crates/agent/src/control.rs) : le *canal de contrôle* d'une fenêtre déjà ouverte. L'agent travaille dans la note, sous vos yeux.

Derrière elles, un seul couloir, [`handle`](https://github.com/lebarde/pyrite/blob/main/crates/agent/src/protocol.rs), et tout au bout une ligne que vous connaissez par cœur :

```rust crates/agent/src/protocol.rs
s.run(command, &p).map_err(|e| e.to_string())
```

`Session::run`, la porte du [clic](Un%20clic%20devient%20une%20action.md) et de [la lettre](Une%20lettre%20arrive%20sur%20le%20disque.md). Un agent peut faire ce que vous pouvez faire, rien de plus, et avec les mêmes promesses.

## 2. Que peut-on demander ?

Pyrite a plus de cinq cents commandes. Il faut les faire connaître à l'agent qui le découvre, mais pas toutes d'un coup : ce que l'on dit à un agent est relu à chacun de ses tours, et payé à chaque fois.

MCP ne montre donc que sept outils, et deux d'entre eux suffisent presque à tout : `list_commands`, qui décrit les commandes dont on est curieux, et `execute`, qui en lance une.

```rust crates/agent/src/mcp.rs
"execute" => crate::protocol::handle(s, &req("engine.execute", args.clone())),
```

Et qui tient ces descriptions à jour ? Personne. Elles viennent de l'endroit même où la commande dit ce qu'elle prend ([Déclarer une seule fois](../Carnet/D%C3%A9clarer%20une%20seule%20fois.md)) :

```rust crates/engine/src/cmd/text.rs
pub struct Text {
    /// What to type (it replaces the selection).
    text: String,
```

Le commentaire que vous venez de lire (« ce qu'il faut taper, à la place de la sélection »), c'est lui que lit l'agent.

## 3. L'erreur

Notre agent n'a pas demandé. Il a deviné, et il a écrit `txt` au lieu de `text`. Beaucoup de programmes ignoreraient un mot qu'ils ne connaissent pas, n'inséreraient rien, et répondraient *c'est fait*. L'agent vous dirait alors que le lait est sur la liste.

Dans Pyrite, [`parse`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/params.rs) lit les paramètres avant que la commande commence, et refuse ce qu'il n'attend pas. La réponse est écrite pour quelqu'un qui peut se corriger :

```text
bad parameters: unknown parameter `txt`; accepted: `text`, `autoPair`
```

Une dernière délicatesse : pour MCP, ce n'est pas une panne du protocole, mais le *résultat* de l'outil, marqué comme une erreur. Une panne, le logiciel de l'agent peut la garder pour lui ; un résultat, il le montre à l'agent.

```rust crates/agent/src/mcp.rs
Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
```

L'agent lit, écrit `text`, et le lait est sur la liste.

## 4. La haie

Un agent lit des choses écrites par d'autres : une page web, une note reçue. L'une d'elles peut lui dire d'aller voir ailleurs sur votre disque. On ne sait pas rendre un agent insensible à cela. On peut planter une haie autour du jardin :

```text
pyrite-cli mcp --read-root ~/Notes --write-root ~/Notes
```

Chaque commande qui touche à un fichier doit d'abord montrer son chemin à [`FileAccess`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/io.rs) :

```rust crates/engine/src/io.rs
Some(root) if resolved.starts_with(root) => Ok(resolved),
Some(root) => Err(CmdError::Access(format!("outside the {what} root {}: {}", root.display(), p.display()))),
```

Le mot important est `resolved` : le chemin une fois suivis ses `..` et ses liens symboliques. `~/Notes/../.ssh` commence par `~/Notes`, et cela ne lui sert à rien.

Sans ces deux options, l'agent a vos propres droits. C'est écrit dans [mcp.md](https://github.com/lebarde/pyrite/blob/main/docs/mcp.md), et c'est bon à savoir.

## 5. La clé

Le canal de contrôle, lui, écoute sur un port de votre ordinateur. Tout programme qui y tourne peut frapper, et même une page web peut essayer. Chaque fenêtre qui ouvre un canal tire donc une clé au hasard, et l'écrit dans un fichier que vous seul pouvez lire. Qui donne la bonne clé peut déjà lire vos fichiers, et ne gagne rien à passer par ici.

```rust crates/agent/src/control.rs
if !same_key(k, key) {
```

[`same_key`](https://github.com/lebarde/pyrite/blob/main/crates/agent/src/control.rs) compare toutes les lettres, même quand la première est fausse. Une comparaison qui s'arrêterait à la première différence répondrait un peu plus vite à une clé toute fausse qu'à une clé presque juste, et avec de la patience on devine une clé à ces petits retards.

## 6. Dans votre fenêtre

Le canal a ses propres threads, et la session appartient à celui de la fenêtre ([Partager le travail](../Carnet/Partager%20le%20travail.md)). Personne ne la partage : on laisse un message. Le canal dépose la demande dans une boîte aux lettres, réveille la fenêtre, et attend la réponse. Au début de l'image suivante, [`App::logic`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/lib.rs) vide la boîte :

```rust crates/ui/src/lib.rs
let pending: Vec<ControlRequest> = rx.try_iter().collect();
for req in pending {
    let reply = handler(&mut self.session, &req.request);
    let _ = req.reply.send(reply);
}
```

Un agent ne change donc jamais une note pendant qu'on la dessine, ni entre deux moitiés de ce que vous faites. Sa commande passe avant la vôtre ou après. Et comme elle est passée par la porte, elle a laissé une étape d'annulation : si le lait ne vous plaît pas, Ctrl+Z.

## Voyez par vous-même

Vous pouvez être l'agent. Dans un dossier vide, avec une ligne par message :

```text
echo '- bread' > Shop.md
pyrite-cli mcp --read-root . --write-root .
```

(Depuis les sources : `cargo build -p pyrite-cli`, puis `target/debug/pyrite-cli`.) Tapez, ou collez :

```json
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"execute","arguments":{"command":"text.insert","params":{"txt":"milk"}}}}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"batch","arguments":{"steps":[{"command":"file.open","params":{"path":"Shop.md"}},{"command":"caret.docEnd"},{"command":"text.insert","params":{"text":"\n- milk"}},{"command":"file.save"}]}}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"execute","arguments":{"command":"file.open","params":{"path":"../secret.md"}}}}
```

La première reçoit l'erreur de l'étape 3, la deuxième écrit le lait dans le fichier, la troisième se heurte à la haie.

Puis cassez quelque chose. Dans `serve_connection` (`crates/agent/src/control.rs`), écrivez `false` au lieu de `!same_key(k, key)`, pour que n'importe quelle clé ouvre, et lancez `cargo test -p pyrite-agent`. Un test échoue, `requests_need_the_key`.

## Les tests qui tiennent tout cela

- [`schemas_are_listed_and_wrong_parameters_named`](https://github.com/lebarde/pyrite/blob/main/crates/agent/src/mcp.rs) : les étapes 2 et 3
- [`confinement_refuses_paths_outside_the_roots`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/io.rs) : l'étape 4
- [`a_slow_or_crowding_client_is_turned_away`](https://github.com/lebarde/pyrite/blob/main/crates/agent/src/control.rs) et [`the_key_file_is_readable_by_its_user_only`](https://github.com/lebarde/pyrite/blob/main/crates/agent/src/control.rs) : l'étape 5
- [`hostile_params_per_schema_never_panic`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/tests.rs) : toutes les sortes de bêtises, pour chaque paramètre de chaque commande
