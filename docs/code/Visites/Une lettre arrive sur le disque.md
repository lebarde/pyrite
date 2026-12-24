---
tags: [visite]
english: "[[A letter reaches the disk]]"
---
Une liste de courses dit *Buy bred*, avec une faute : il faudrait *bread*. Vous placez le curseur devant le `d` et vous tapez un `a`. Le mot est juste aussitôt ; deux secondes plus tard, le fichier l'est aussi. Cette visite suit la lettre jusqu'en bas, et tourne presque tout entière autour d'une question : comment modifier les notes de quelqu'un sans jamais les perdre ? [In English](../Visits/A%20letter%20reaches%20the%20disk.md).

```mermaid
sequenceDiagram
actor Vous
participant F as Fenêtre (ui)
participant S as Session (engine)
participant D as Disque
Vous->>F: la touche a
F->>S: lance text.insert
Note over S: une copie gardée, une ligne changée
S-->>F: c'est fait
F-->>Vous: Buy bread
Note over F: deux secondes sans frappe
F->>S: lance file.save
S->>D: toute la note, dans un nouveau fichier à côté
S->>D: le nouveau fichier prend le nom de la note
```

## 1. La touche arrive

Une touche réveille la fenêtre, et une image commence ([Le mode immédiat](../Carnet/Le%20mode%20imm%C3%A9diat.md)). Parmi ses premières étapes, [`App::keyboard`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/keys.rs) lit ce qui s'est passé depuis l'image précédente. Le système dit deux choses : *la touche A est enfoncée*, pour les raccourcis, et *voici du texte*, pour la frappe. La seconde est juste même quand la lettre a demandé plusieurs touches, un `ê` ou un mot japonais :

```rust crates/ui/src/keys.rs
self.typed("text.insert", json!({"text": text, "autoPair": true}));
```

C'est déjà une commande, avec ses paramètres. [`App::typed`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/keys.rs) ajoute ce que seule la fenêtre sait : le mode Lecture ne reçoit pas de frappe, et dans un tableau un `|` est du texte, pas une nouvelle colonne. Puis elle frappe à la porte.

## 2. Avant de toucher à quoi que ce soit, une copie

La porte, c'est `Session::run`, rencontrée dans [la première visite](Un%20clic%20devient%20une%20action.md). Cette fois la commande change la note : [`Session::before`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/session.rs) la garde donc d'abord telle qu'elle est. Cette copie sert deux fois : à tout remettre en place si la commande échoue, et à annuler.

Copier toute la note à chaque lettre, cela semble fou. Ce le serait si la note était un long texte. C'est une liste de lignes, et copier la liste *partage* les lignes ([Partager au lieu de copier](../Carnet/Partager%20au%20lieu%20de%20copier.md)).

L'historique ne reçoit pas non plus une étape par lettre, sinon Ctrl+Z serait une punition. Une commande peut rejoindre la frappe qui la précède :

```rust crates/engine/src/session.rs
let joins_typing = spec.joins_typing && self.tab.typing_open;
```

Déplacer le curseur termine la frappe, et la lettre suivante ouvre une nouvelle étape.

## 3. La commande

Voici tout ce que c'est, taper une lettre : [`insert`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/cmd/text.rs), une fois réglé le cas des parenthèses qui se ferment seules :

```rust crates/engine/src/cmd/text.rs
delete_selection(s)?;
let end = s.tab.doc.insert_text(s.tab.sel.focus, text)?;
s.tab.sel = Selection::caret(end);
```

Enlever ce qui est sélectionné, écrire, placer le curseur après. Chaque `?` veut dire *si cela s'est mal passé, on s'arrête ici et on le dit* ([Les erreurs sont des valeurs](../Carnet/Les%20erreurs%20sont%20des%20valeurs.md)). Rien à ranger en partant : l'étape 2 a la copie.

## 4. Une ligne change

[`Document::insert_text`](https://github.com/lebarde/pyrite/blob/main/crates/model/src/lib.rs) habite la crate `model`, qui ne connaît ni fenêtre ni fichier. Elle commence par douter de celui qui l'appelle : y a-t-il une ligne 0, et son octet 7 est-il bien une place entre deux caractères ? La position peut venir d'un agent, ou d'un script écrit un mauvais jour. Puis elle demande la ligne, pour y écrire :

```rust crates/model/src/lib.rs
self.blocks.get_mut(i).map(Arc::make_mut).ok_or(ModelError::NoBlock(i, n))
```

C'est dans `Arc::make_mut` que le partage devient rentable. La copie de l'étape 2 tient encore cette ligne ; la ligne est donc dédoublée maintenant, et seul le double change. Une ligne copiée, sur dix ou sur deux cent mille.

## 5. La nature des lignes suit le texte

De retour dans `Session::run`, il reste une chose à faire. Si vous aviez tapé une espace après un `#`, la ligne serait devenue un titre. Personne ne guette ce moment. Après chaque commande qui peut changer la note, [`Document::reclassify_changed`](https://github.com/lebarde/pyrite/blob/main/crates/model/src/lib.rs) regarde les lignes qui ne sont plus les mêmes que dans la copie, et déduit de leur texte ce qu'elles sont.

C'est une règle de tout le bâtiment : **le texte fait foi**. Titres, tâches et liens ne sont jamais rangés à côté de lui, donc ils ne peuvent jamais le contredire.

L'onglet est maintenant marqué `dirty`, « sale » : il contient quelque chose que le disque n'a pas.

## 6. La même image la montre

Tout cela s'est passé au début de l'image. Le dessin vient après, il lit la session, et il y trouve *Buy bread*. Votre lettre est dans l'image même que sa touche a demandée.

[`Editor::layout`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/editor/layout.rs) met en page chaque ligne visible, ou la retrouve dans son cache. Comment sait-il qu'une ligne n'a pas changé ? Il ne compare pas les textes ; il regarde si c'est la même ligne, à la même adresse en mémoire :

```rust crates/ui/src/editor/layout.rs
let addr = Arc::as_ptr(block) as usize;
if let Some(c) = self.cache.get_mut(&addr)
    && Arc::ptr_eq(&c.block, block)
    && c.key == key
```

La ligne où vous avez tapé a été dédoublée à l'étape 4 : nouvelle adresse, nouvelle mise en page. Les autres n'ont pas bougé. On partageait les lignes pour pouvoir annuler, et le dessin en profite.

## 7. Deux secondes de silence

Après chaque modification, `App::run_with` note l'heure. À chaque image, [`App::autosave`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/lib.rs) regarde depuis combien de temps c'était :

```rust crates/ui/src/lib.rs
let waited = self.now - t;
if waited >= AUTOSAVE_AFTER {
    self.save_now();
} else {
    ctx.request_repaint_after(std::time::Duration::from_secs_f64(AUTOSAVE_AFTER - waited));
}
```

Le `else` compte. Au repos, aucune image n'est dessinée, donc personne ne regarderait l'heure : la fenêtre demande qu'on la réveille le moment venu. Alors `save_now` lance `file.save`, une commande comme une autre, par la même porte.

## 8. Le disque

[`save`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/cmd/file.rs) est une suite de précautions, dans l'ordre où l'on pourrait perdre quelque chose.

**Quelqu'un d'autre a écrit dans ce fichier ?** Pyrite retient la date et la taille de chaque fichier qu'il a lu. Si elles ont changé (un outil de synchronisation, un autre éditeur), il n'écrit pas ; il garde les deux versions à portée de main, et vous demande :

```rust crates/engine/src/cmd/file.rs
crate::disk::check_write(s, &target)?;
```

**Le premier enregistrement par-dessus ce fichier ?** La version du disque, celle d'avant Pyrite, part dans la récupération de fichiers.

**Une coupure de courant au milieu ?** Voici la plus belle astuce de la visite, et elle est ancienne. On n'écrit jamais par-dessus la note. [`atomic_write`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/io.rs) écrit le texte dans un nouveau fichier à côté, attend que le disque l'ait vraiment, puis lui donne le nom de la note :

```rust crates/engine/src/io.rs
write(&tmp)?;
fs::keep_permissions(dest, &tmp)?;
fs::rename(&tmp, dest)
```

Un renommage est fait ou n'est pas fait, jamais à moitié. À quelque instant que le courant tombe, le fichier contient toute l'ancienne note ou toute la nouvelle.

Pour finir, l'index du coffre relit la note ([`saved`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/vault.rs)). La recherche, les rétroliens et le graphe savent désormais que vous achetez du pain.

## Voyez par vous-même

Démarrez Pyrite pour qu'il dise ce qu'il exécute, et tapez une lettre dans une note d'un coffre que vous pouvez abîmer :

```text
PYRITE_VERBOSE=1 cargo run -p pyrite -- --vault un/coffre/pour/essayer
```

Pour la lettre de cette visite, le terminal affiche :

```text
[pyrite] text.insert {"autoPair":true,"text":"<1 chars>"} 0.17 ms ok
[pyrite] file.save {} 18.37 ms ok
```

La lettre a pris moins d'une milliseconde, l'enregistrement cent fois plus : il passe presque tout ce temps à attendre le disque. Remarquez `<1 chars>` : la trace dit combien vous avez tapé, jamais quoi.

Sous Linux, l'outil strace montre l'astuce de l'étape 8 telle que la voit le système (heures enlevées, chemins raccourcis) :

```text
openat(".pyrite-save-114638-4.tmp", O_WRONLY|O_CREAT|O_EXCL) = 20
fsync(20) = 0
rename(".pyrite-save-114638-4.tmp", "Shop.md") = 0
```

Puis cassez quelque chose. Dans `save`, enlevez la ligne `crate::disk::check_write(s, &target)?;` et lancez `cargo test -p pyrite-ui files`. Un test échoue, `autosave_asks_before_overwriting_an_outside_change`. Sans cette ligne, une note modifiée sur votre téléphone disparaîtrait le jour où votre ordinateur enregistre l'ancienne.

## Les tests qui tiennent tout cela

- [`typing_is_one_undo_step_and_caret_moves_split_it`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/tests.rs) : l'étape 2
- [`snapshots_share_untouched_blocks`](https://github.com/lebarde/pyrite/blob/main/crates/model/src/lib.rs) : l'étape 4
- [`unchanged_lines_come_from_the_layout_cache`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/tests/editor.rs) : l'étape 6, qui compte les lignes remises en page après une lettre : une seule
- [`notes_are_saved_after_a_pause_in_typing`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/tests/files.rs) : l'étape 7
- [`a_save_never_overwrites_an_outside_change`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/disk.rs) et [`save_then_open_round_trips_and_leaves_no_temporary_file`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/io.rs) : l'étape 8
