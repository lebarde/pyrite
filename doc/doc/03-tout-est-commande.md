# 03 · Tout est une commande

> Chaque comportement visible par l'utilisateur est une **commande** : un identifiant stable,
> un libellé, un emplacement dans l'interface, un raccourci, une description des paramètres,
> un exemple, une condition de disponibilité et une fonction. L'interface, le clavier, la
> palette, la CLI, le canal de contrôle, MCP, les macros et les tests passent **tous** par la
> même fonction : `Session::run(id, params)`.

## Pourquoi c'est le cœur de la méthode

Une fonction appelée directement par un bouton n'existe que pour ce bouton. Une commande existe
pour **tout le monde** :

```text
           bouton ─┐
        raccourci ─┤
          palette ─┤
             menu ─┤                         ┌─> undo / redo / repeat
            macro ─┼─> Session::run(id, p) ──┼─> retour arrière sur erreur
              CLI ─┤                         ├─> filet anti-panique
 canal de contrôle ─┤                         ├─> enregistrement de macro
              MCP ─┤                         └─> message dans la barre d'état
            tests ─┘
```

Conséquences directes :

- **Un agent peut tout faire**, puisqu'il a le même vocabulaire que l'utilisateur.
- **Les tests de structure couvrent tout** : une boucle sur le registre teste chaque commande.
- **La parité se mesure** : le catalogue de la référence pointe vers des identifiants ; il
  suffit de demander au registre s'ils existent.
- **Les macros et « Répéter » sont gratuits** : ce sont des listes de `(id, params)`.
- **La personnalisation est gratuite** : raccourcis, barres d'outils, menus sont des listes
  d'identifiants.
- **L'interface devient mince** : elle affiche l'état et lance des commandes.

## Anatomie d'une commande

Code complet : [`templates/04-crate-engine.md`](../templates/04-crate-engine.md) (`lib.rs`, `cmd/*.rs`).

```rust
CommandSpec::new("format.bold", "Bold", "Home › Font", bold)   // id, libellé, emplacement, fonction
    .key("Mod+B")                                              // raccourci portable (Mod = Ctrl ou ⌘)
    .params(r#"{"value"?: bool (default: toggle)}"#)           // pour les humains et les agents
    .example(r#"{"value": true}"#)                             // doit marcher sur le document d'exemple (testé)
    .when(|s| if s.sel.is_collapsed() { Some("select some text first") } else { None })
// .pure()       : ne modifie pas le document (navigation, requête, export)
// .no_history() : gère lui-même les piles d'annulation (Undo, Redo)
```

| Champ | Règle |
|---|---|
| `id` | `domaine.nomEnCamel` (`file.saveAs`, `table.insertRow`). **Stable** : jamais renommé après publication (les macros, scripts et agents s'en servent). Un alias si vraiment nécessaire. |
| `label` | Le nom de la fonction, en anglais par défaut ; traduit par l'interface. Jamais le texte exact de la référence au-delà du nom de fonction. |
| `location` | Où elle vit dans l'interface (`Insert › Tables`). Sert au regroupement du catalogue et à la palette. `Agents` pour les commandes sans place dans l'interface (`select.set`, `document.inspect`). |
| `shortcut` | Forme portable : `Mod+Shift+S`, `F4`, `Enter`. Unicité testée. Les différences par plateforme se règlent par une fonction (`mac_or("⌘…", "Ctrl+…")` dans WordCraft). |
| `params` | Description lisible du JSON attendu. Optionnels marqués `?`. |
| `example` | Un objet JSON qui **réussit** sur le document d'exemple (test `every_example_runs_and_undo_restores`). C'est aussi la meilleure doc pour un agent. |
| `mutates` / `history` | Déterminent instantané, annulation, état « modifié », retour arrière. |
| `enabled` | `None` = disponible ; `Some(raison)` = grisé, avec une raison **actionnable** (« select some text first »), montrée en infobulle et renvoyée aux agents. |
| `run` | `fn(&mut Session, &Value) -> Result<Value, CmdError>`. Renvoie un résultat JSON utile (position du curseur, nombre d'éléments…). |

### Les erreurs

```rust
pub enum CmdError {
    Unknown(String),   // id inconnu
    Params(String),    // paramètres invalides : dire lequel et ce qui est attendu
    Disabled(String),  // pas disponible maintenant : dire pourquoi
    Access(String),    // fichier hors des racines autorisées
    Failed(String),    // échec (lecture, écriture, état) : dire quoi
}
```

Un message d'erreur est lu par un humain dans la barre d'état **et** par un agent qui doit se
corriger : il nomme le paramètre, la valeur attendue, la raison. « bad parameters: `level` is 0,
1, 2 or "quote" » vaut mieux que « invalid input ».

## Règles d'écriture des commandes

1. **Une commande programmatique n'ouvre jamais de dialogue.** Le dialogue est une affaire de
   l'interface : elle demande le chemin, puis lance `file.saveAs {"path": …}`. Les commandes
   d'interface pure (`ui.dialog`, `ui.tab`) vivent dans la crate d'interface, préfixées `ui.`.
2. **Valider tous les paramètres** avant de modifier quoi que ce soit, avec les aides `p::*`
   (`req_str`, `usize`, `f64` qui filtre NaN/infini, `bool`).
3. **Ne pas toucher au disque** : passer par `crate::io` (testé).
4. **Une commande peut en appeler d'autres** (`s.run(...)`) : Répéter, macros, commandes
   composées. Les commandes imbriquées ne créent pas d'étape d'annulation : l'ensemble est une
   seule étape, et un échec au milieu annule tout.
5. **Paramètres plats et nommés** : `{"text": "…"}` plutôt que des tableaux positionnels ;
   `value` pour la valeur principale ; sans `value`, une bascule bascule.
6. **Les états pour l'interface sont aussi des commandes pures** (`format.state`) : l'interface
   et l'agent lisent le même état.
7. **Un module par domaine** (`cmd/text.rs`, `cmd/format.rs`…), chacun exposant `specs()` ;
   `cmd::registry()` les assemble.

## Le registre

```rust
pub struct Registry { specs: Vec<CommandSpec>, by_id: HashMap<&'static str, usize> }
impl Registry {
    pub fn get(&self, id: &str) -> Option<&CommandSpec>;
    pub fn all(&self) -> &[CommandSpec];
    pub fn describe(&self) -> Value;                   // pour `commands`, MCP list_commands, la palette
    pub fn by_shortcut(&self, key: &str) -> Option<&CommandSpec>;
}
```

Le registre est construit une fois (`OnceLock`) et partagé par `Arc` entre les sessions. Une
session de test peut recevoir son propre registre (`Session::with_registry`), par exemple avec
une commande qui panique volontairement.

## Commandes d'interface (`ui.*`)

Certaines actions n'ont de sens qu'avec une fenêtre : changer d'onglet, ouvrir un dialogue,
changer de thème, cliquer à des coordonnées, faire une capture. Elles suivent le même modèle
(un identifiant, des paramètres JSON) mais vivent dans la crate d'interface, et le canal de
contrôle de la fenêtre les expose (`ui.click`, `ui.key`, `ui.screenshot`). Ainsi un agent peut
aussi tester l'interface elle-même.

## Ce que coûte une nouvelle commande

Avec le squelette, ajouter une commande, c'est : une entrée dans `specs()`, une fonction `run`,
un test de comportement si elle reproduit un comportement observé, une ligne dans le catalogue
si elle correspond à une fonction de la référence. Elle hérite **sans rien écrire** de :
l'annulation, le retour arrière, le filet anti-panique, le test des paramètres absurdes, le
test de l'exemple et de l'annulation, la CLI, le canal de contrôle, MCP, la palette, les macros,
la mesure de parité.

Recette détaillée : [`process/recette-fonctionnalite.md`](../process/recette-fonctionnalite.md) ;
liste de contrôle : [`checklists/nouvelle-commande.md`](../checklists/nouvelle-commande.md).
