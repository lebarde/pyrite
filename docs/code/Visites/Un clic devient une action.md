---
tags: [visite]
english: "[[A click becomes an action]]"
---
Une note dit *Go to Goal now.* Vous cliquez sur **Goal**, et la note *Goal* s'ouvre. Entre les deux, quelques centièmes de seconde et huit étapes. [In English](../Visits/A%20click%20becomes%20an%20action.md).

```mermaid
sequenceDiagram
actor Vous
participant F as Fenêtre (ui)
participant S as Session (engine)
Vous->>F: un clic, quelque part sur l'écran
Note over F: quelle note, quelle ligne, quel caractère ?
Note over F: un lien : le suivre
F->>S: lance link.followLink, ligne 0, octet 9
S->>S: lance file.open, Goal.md
S-->>F: c'est fait
Note over F: l'image suivante montre ce que contient la session
F-->>Vous: la note Goal
```

## 1. Une image commence

Le bouton de la souris remonte. Le système prévient egui, egui demande une image, et [`App::window`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/frame.rs) s'exécute : toute la fenêtre, redessinée de haut en bas. Aucun bouton n'attend son clic nulle part, ce qui surprend tout le monde la première fois ([Immediate mode](../Notions/Immediate%20mode.md), en anglais comme les autres notions).

Cette fonction est une bonne première page à lire. C'est la liste des étapes d'une image, et presque rien d'autre.

```rust crates/ui/src/frame.rs
self.ready(&ctx);
self.input(&ctx);
self.keyboard_owner(&ctx);
let asks = self.places(ui, &ctx);
```

[`App::places`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/frame.rs) met chaque chose à sa place : les barres, les panneaux latéraux, puis la note dans l'espace qui reste.

## 2. La note est mise en page, puis elle écoute

[`Editor::show_note`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/editor/mod.rs) dessine la note. Elle met en page les lignes visibles, pas les autres, et réserve ensuite la surface qu'elles couvrent :

```rust crates/ui/src/editor/mod.rs
let (lines, rule_rect) = self.place(ui, look, note, at, runs, rule.as_ref());
…
let resp = ui.allocate_rect(content, if finger { Sense::click() } else { Sense::click_and_drag() });
```

`resp` est la réponse d'egui pour cette surface : le pointeur est-il dessus, a-t-on cliqué, et où ? Notre clic est là. Pour egui, il est tombé dans un grand rectangle, rien de plus. Ce qu'il y avait *dans* le rectangle, c'est à Pyrite de le trouver, et `lines`, qui vient d'être fabriqué, va le lui dire.

## 3. D'un point à un endroit du texte

Voici le cœur de la visite. Ce que vous voyez n'est pas ce que contient le fichier :

| Dans le fichier | À l'écran |
|---|---|
| `Go to [[Goal]] now.` | `Go to Goal now.` |

Les crochets sont cachés, donc les caractères ne tombent pas en face. Chaque ligne garde pour cela une petite carte, une liste de [`Seg`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/editor/layout.rs) : *ces caractères affichés viennent de ces octets de la source.*

```rust crates/ui/src/editor/layout.rs
pub(super) struct Seg {
    /// Shown characters (galley char indices).
    pub(super) shown: Range<usize>,
    /// Source bytes in the block.
    pub(super) source: Range<usize>,
```

(Un *galley* est le mot d'egui pour un texte mis en page, prêt à peindre.)

Vous avez cliqué sur le `o` de Goal. [`target_at`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/editor/hit.rs) trouve la ligne sous le pointeur, et [`Line::link_under`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/editor/layout.rs) fait le reste : le caractère affiché à cet endroit porte le numéro 7 ; la carte dit que c'est l'octet 9 de la source ([pourquoi des octets ?](../Notions/Bytes%20and%20characters.md)) ; l'octet 9 est dans un lien. La réponse est une `Target::Link`.

Une règle intervient ici, choisie par l'auteur de Pyrite. Tant que le curseur est *dans* un lien, vous êtes en train de l'écrire : un clic place le curseur au lieu de quitter la note. Ctrl+clic (`command`) le suit quand même :

```rust crates/ui/src/editor/hit.rs
(command || !line.edits(link)).then(|| Target::Link(Pos::new(line.block, off)))
```

## 4. L'éditeur demande, il ne fait pas

[`Editor::mouse`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/editor/pointer.rs) sait maintenant ce qui a été cliqué. Il n'ouvre rien. Il répond par une valeur, `Action::FollowLink`, qui remonte à travers les fonctions qui l'ont appelé.

Il ne pourrait pas faire plus s'il le voulait : on lui a prêté la session pour la lire, pas pour la changer. C'est d'abord une règle de Rust, et ensuite une bonne habitude ([Asking, not doing](../Notions/Asking,%20not%20doing.md)).

## 5. L'action devient une commande

Le dessin est terminé. [`App::act`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/lib.rs) reçoit l'action et la traduit :

```rust crates/ui/src/lib.rs
if let Ok(r) = self.run_with("link.followLink", json!({"at": at, "newTab": new_tab}))
```

À partir d'ici, il n'y a plus de souris : seulement un nom, `link.followLink`, et ses paramètres en JSON. Ctrl+Entrée avec le curseur sur le lien, la palette, ou un agent qui le demande depuis un autre programme arriveraient avec le même nom. C'est le passage étroit du bâtiment : tout passe par là.

## 6. Les règles de la maison

[`App::run_with`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/lib.rs) ajoute ce qui n'a de sens qu'avec une personne devant la fenêtre : demander avant de supprimer un fichier, laisser le texte tranquille en mode Lecture, retenir l'heure de la dernière modification pour l'enregistrement automatique. Rien de cela ne concerne notre clic. Les agents et la ligne de commande ne passent pas par ici : il n'y a personne à qui demander.

## 7. La porte

[`Session::run`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/session.rs) cherche le nom dans le registre, vérifie que la commande a le droit de s'exécuter maintenant, et la lance. Cela vaut la peine de la lire lentement, car toutes les promesses de Pyrite sur vos notes sont tenues ici, une seule fois, pour les cinq cents commandes :

```rust crates/engine/src/session.rs
let before = self.before(spec);
let each = self.cursors_for(spec, params);
…
let result = self.call(spec, params, each);
…
    Err(e) => self.failed(e, before),
```

Quand une commande peut changer la note, `before` garde l'onglet tel qu'il est, et `failed` le remet en place. (Suivre un lien ne change aucune note : rien n'est gardé pour la nôtre.) Et si une commande *plante*, `Session::call` rattrape la chute et en fait une erreur comme une autre, car un bug dans une commande ne doit pas emporter votre travail.

## 8. La commande

Et enfin, une fonction qui sait ce que veut dire suivre un lien, [`follow_link`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/cmd/links.rs). Elle lit le lien à la ligne 0, octet 9, trouve la note qu'il nomme, la crée si elle n'existe pas encore, et l'ouvre en frappant de nouveau à la même porte :

```rust crates/engine/src/cmd/links.rs
s.run("file.open", &json!({"path": opened, "newTab": new_tab}))?;
```

Une commande faite de commandes. `file.open` s'occupe de la note que l'on quitte (enregistrée si besoin), et `follow_link` n'a pas à y penser.

Une adresse web s'arrête plus tôt : le moteur ne lance jamais de programme. Il répond par l'adresse, et `App::act` la confie à votre navigateur.

## Et l'écran ?

Personne ne dit à la fenêtre de montrer la nouvelle note. egui dessine une image de plus après chaque événement, cette image lit la session, et la session contient *Goal*. La visite finit là où elle a commencé, à l'étape 1.

## Voyez par vous-même

Démarrez Pyrite pour qu'il dise ce qu'il exécute, et cliquez sur un lien de cette page :

```text
PYRITE_VERBOSE=1 cargo run -p pyrite -- --vault docs/code
```

Pour le clic de cette visite, le terminal affiche :

```text
[pyrite]   file.open {"newTab":false,"path":"Goal.md"} 0.03 ms ok
[pyrite] link.followLink {"at":{"block":0,"off":9},"newTab":false} 6.51 ms ok
```

La ligne en retrait est la commande lancée par l'autre ; elle finit avant, donc elle s'affiche avant.

Puis cassez quelque chose. Dans `target_at`, enlevez `command ||` et lancez `cargo test -p pyrite-ui links`. Un test échoue, `mod_click_on_a_link_opens_a_new_tab_everywhere` : c'est ainsi que se garde une règle de l'étape 3.

## Les tests qui tiennent tout cela

- [`a_click_follows_a_link_on_the_carets_line`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/tests/links.rs) : l'étape 3, au pixel près
- [`every_view_opens_a_note_by_the_same_gestures`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/tests/gestures.rs) : les mêmes clics, dans chaque vue qui montre une note
- [`a_failed_command_changes_nothing`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/tests.rs) et [`a_panicking_command_is_contained`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/tests.rs) : l'étape 7
