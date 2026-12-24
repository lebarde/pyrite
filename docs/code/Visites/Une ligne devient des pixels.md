---
tags: [visite]
english: "[[A line becomes pixels]]"
---
Dans le fichier, `- Buy **bread** today`. À l'écran, une puce ronde et trois mots, dont un en gras. Plus de tiret, plus d'étoiles. Cette visite suit la ligne de l'un à l'autre. Nous verrons en chemin où sont passées les étoiles, et pourquoi rien n'en a été perdu. [In English](../Visits/A%20line%20becomes%20pixels.md).

```mermaid
flowchart TB
text["la ligne, telle que dans le fichier"] --> runs["des morceaux : ce qui se montre, ce que c'est (render)"]
runs --> styled["habillés : quelle couleur, quelle police (style)"]
styled --> galley["un galley : chaque lettre à sa place (egui)"]
galley --> pixels["des triangles, puis des pixels"]
```

## 1. Quelles lignes ?

Une image dispose de seize millisecondes, et la note a peut-être 200 000 lignes. La première question n'est donc pas comment dessiner une ligne, mais lesquelles laisser tranquilles. [`Editor::runs`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/editor/place.rs) garde celles que l'on voit, et une hauteur d'écran de plus de chaque côté, puisque le défilement va les montrer :

```rust crates/ui/src/editor/place.rs
let mut runs = vec![around(viewport.min.y - above - over, viewport.max.y - above + over)];
```

Une difficulté se cache ici. Pour savoir quelles lignes sont visibles, il faut connaître la hauteur de toutes celles d'au-dessus, et elles n'ont jamais été mises en page. [`Heights`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/editor/heights.rs) donne à chacune une estimation d'après sa longueur, et la remplace par la vraie hauteur une fois la ligne montrée. La barre de défilement d'une longue note est une estimation raisonnable, qui s'améliore à mesure que vous lisez.

Parmi les lignes gardées, celles déjà mises en page viennent du cache ([Une lettre arrive sur le disque](Une%20lettre%20arrive%20sur%20le%20disque.md), étape 6). La nôtre est nouvelle. Continuons.

## 2. Qu'y a-t-il dans la ligne ?

C'est la crate `render` qui répond, et elle ne sait rien des fenêtres. [`render_line_at`](https://github.com/lebarde/pyrite/blob/main/crates/render/src/lib.rs) regarde d'abord comment la ligne commence : `- `, c'est donc un élément de liste, appelé `li`. Puis [`parse`](https://github.com/lebarde/pyrite/blob/main/crates/render/src/inline.rs) lit le reste de gauche à droite, et marie les étoiles. Quand deux paires se répondent, elle note trois choses : l'ouverture, le tout, la fermeture.

```rust crates/render/src/inline.rs
push(out, kind, open_start, close_end);
push(out, Kind::Marker, close_start, close_end);
```

Elle les *note*. Le texte lui-même n'est pas touché, pas d'un octet.

## 3. Caché, pas supprimé

D'après ces notes, la ligne est coupée en morceaux, des *runs*, qui ont chacun un seul aspect :

| Octets | Texte | C'est | Cela se montre comme |
|---|---|---|---|
| 0 à 2 | `- ` | une puce | un rond à la place |
| 2 à 6 | `Buy ` | | lui-même |
| 6 à 8 | `**` | de la syntaxe, dans du gras | rien |
| 8 à 13 | `bread` | du gras | lui-même |
| 13 à 15 | `**` | de la syntaxe, dans du gras | rien |
| 15 à 21 | ` today` | | lui-même |

Relisez la première colonne : 0 à 2, 2 à 6, 6 à 8… Ni trou, ni chevauchement. C'est la règle sur laquelle repose tout l'éditeur : **les morceaux couvrent la ligne**. Les étoiles sont toujours là, dans un morceau marqué [`Display::Hidden`](https://github.com/lebarde/pyrite/blob/main/crates/render/src/lib.rs). C'est ainsi qu'un clic sur *bread* retrouve le chemin de l'octet 8 ([Un clic devient une action](Un%20clic%20devient%20une%20action.md), étape 3).

C'est aussi ainsi que marche l'aperçu en direct. Placez le curseur dans le mot, et la même fonction, à qui l'on dit où est le curseur, répond `Display::Text` pour ses étoiles. Elles reviennent ; elles n'étaient jamais parties.

## 4. À quoi ressemble le gras ?

Jusqu'ici, *bread* est `strong`, et c'est tout : `render` n'a pas d'avis sur les couleurs. Le thème en a un. C'est une feuille de style CSS, le langage des pages web, et elle dit :

```css crates/style/src/default.css
strong { font-weight: bold; }
```

Mais le CSS a été fait pour des pages, des arbres d'éléments qui restent en place, et ici rien ne reste ([Le mode immédiat](../Carnet/Le%20mode%20imm%C3%A9diat.md)). Pyrite pose donc sa question avec un chemin, *où sommes-nous ?* : dans `app`, dans `editor`, dans `li`, dans `strong`. Celui qui peint ajoute au chemin chaque élément du morceau, et demande un style :

```rust crates/ui/src/editor/pieces.rs
path.extend(run.nodes.iter().zip(&class_lists).map(|(e, c)| Node::with(e.tag, c)));
let style = look.style(&path);
```

## 5. Quand deux règles se contredisent

Le thème de Pyrite, le vôtre, vos extraits CSS : plusieurs règles peuvent parler du même élément. [`Theme::cascade`](https://github.com/lebarde/pyrite/blob/main/crates/style/src/lib.rs) rassemble celles dont le sélecteur correspond au chemin, et une seule ligne règle toutes leurs disputes :

```rust crates/style/src/lib.rs
decls.sort_by_key(|(imp, spec, ord, _)| (*imp, *spec, *ord));
```

D'abord ce qui est marqué `!important`, puis le sélecteur le plus précis, puis le dernier qui a parlé. Les déclarations sont appliquées dans cet ordre, chacune par-dessus la précédente ; c'est donc le dernier mot qui l'emporte. Ce dont personne ne parle vient du parent : *bread* a la taille et la couleur de sa ligne.

Cela fait beaucoup de travail pour chaque mot de chaque image. D'où [`StyleCache`](https://github.com/lebarde/pyrite/blob/main/crates/style/src/lib.rs) : une note a des milliers de mots, mais seulement quelques dizaines de chemins différents. Chacun est calculé une fois, jusqu'à ce que le thème change.

## 6. Des lettres aux places

Chaque morceau a maintenant son texte et son aspect. [`Run::add`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/editor/run.rs) les met bout à bout dans une seule commande pour egui, et note en même temps quels caractères affichés viennent de quels octets :

```rust crates/ui/src/editor/run.rs
self.job.append(&p.text, lead, format);
self.note_drawn(p);
self.segs.push(Seg {
    shown: self.chars..self.chars.saturating_add(n),
    source: p.source.clone(),
```

Voilà la carte dont se servait le clic de la première visite. Un morceau caché y a son entrée aussi, sans aucun caractère affiché.

egui prend alors les polices et calcule la place de chaque lettre, en allant à la rangée suivante quand la largeur est épuisée. Le résultat s'appelle un *galley* ([Des caractères aux glyphes](../Carnet/Des%20caract%C3%A8res%20aux%20glyphes.md)). C'est l'étape qui coûte cher, et celle que le cache de l'étape 1 épargne.

## 7. Peindre

Ce qui reste est simple, et l'ordre compte : ce qui est peint en dernier est au-dessus. [`paint_line`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/editor/paint.rs) fait la boîte de la ligne, puis le fond de ce qui en a un (le code, le surligné), puis la sélection, puis les lettres :

```rust crates/ui/src/editor/paint.rs
painter.galley(line.origin, Arc::clone(line.galley()), color(layout.style.color));
```

La puce vient après, un petit disque dessiné dans la place qu'on lui a laissée. egui transforme tout cela en triangles, et la carte graphique, qui ne connaît rien d'autre, en fait des pixels.

## Voyez par vous-même

La première moitié de cette visite n'a pas besoin de fenêtre. Demandez les morceaux d'une ligne :

```text
printf -- '- Buy **bread** today\n' > /tmp/Shop.md
cargo run -p pyrite-cli -- run --file /tmp/Shop.md --cmd 'document.render={"block":0,"mode":"reading"}'
```

C'est le tableau de l'étape 3, en JSON. Demandez ensuite au thème ce qu'il fait d'un chemin :

```text
cargo run -p pyrite-cli -- run --sample --cmd 'appearance.inspect={"path":"editor > li.ul > strong"}'
```

Regardez `font_weight` : 700. Demandez maintenant `editor > li.ul > strong > span.marker`, les étoiles elles-mêmes : 400, et une couleur plus pâle. Quand elles se montrent, elles ne sont pas en gras. Le thème le dit dans une règle rien que pour elles.

Puis cassez quelque chose. Dans `crates/style/src/default.css`, écrivez *strng* au lieu de `strong` dans la règle de l'étape 4, et lancez `cargo test -p pyrite-style`. Un test échoue, `the_built_in_theme_only_names_nodes_of_the_tree`, et il donne la ligne. Sur le web, un sélecteur mal orthographié se tait pour toujours. Ici, la liste de ce qu'on peut sélectionner est connue ([`NodeDef`](https://github.com/lebarde/pyrite/blob/main/crates/style/src/vocab.rs)), et l'auteur d'un thème est prévenu.

## Les tests qui tiennent tout cela

- [`a_long_note_lays_out_only_what_is_in_view`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/tests/editor.rs) : l'étape 1
- [`emphasis_follows_commonmark`](https://github.com/lebarde/pyrite/blob/main/crates/render/src/inline.rs) : l'étape 2, et tous les pièges de l'étoile
- [`runs_cover_the_whole_line_in_order`](https://github.com/lebarde/pyrite/blob/main/crates/render/src/lib.rs) et [`live_preview_hides_syntax_except_on_the_caret_line`](https://github.com/lebarde/pyrite/blob/main/crates/render/src/lib.rs) : l'étape 3
- [`shown_and_source_offsets_map_both_ways`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/editor/layout.rs) : la carte de l'étape 6
- [`hostile_lines_never_panic`](https://github.com/lebarde/pyrite/blob/main/crates/render/src/inline.rs) et [`hostile_stylesheets_never_panic`](https://github.com/lebarde/pyrite/blob/main/crates/style/src/lib.rs) : quelle que soit la ligne, quel que soit le thème
