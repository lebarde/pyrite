---
tags: [visite]
english: "[[A vault opens]]"
---
Un coffre est un dossier de fichiers texte, rien de plus. Celui-ci en contient deux : *Shop*, la liste de courses, dit `Buy bread at [[Baker]].` (« acheter du pain chez Baker »), et *Baker*, dans le dossier `People`, donne les jours d'ouverture. *Baker* ne sait rien de *Shop*. Pourtant, ouvrez le coffre, regardez *Baker*, et Pyrite vous dit que *Shop* la mentionne. Il le fait dans un coffre de vingt mille notes, un cinquième de seconde après l'ouverture. Cette visite cherche d'où vient ce savoir. [In English](../Visits/A%20vault%20opens.md).

```mermaid
flowchart TB
folder["le dossier"] --> list["1. lister les fichiers"]
list --> names["2. connaître tous les noms"]
names --> read["3. lire les notes, sur tous les cœurs"]
read --> index["4. les indexer, une par une"]
index --> graph["LinkGraph : qui renvoie à qui"]
```

## 1. Une commande, encore

Vous avez lancé `pyrite --vault notes`. Le programme lit ses arguments, et ce qu'il y trouve devient une commande, comme un clic ([Un clic devient une action](Un%20clic%20devient%20une%20action.md)) :

```rust apps/pyrite/src/main.rs
if let Err(e) = session.run("vault.open", &json!({"path": dir})) {
```

Le sélecteur de coffres de la fenêtre et la ligne de commande lancent la même.

## 2. L'entrée

[`vault_open`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/cmd/file.rs) est une longue liste de petits devoirs : enregistrer et fermer les notes du coffre que l'on quitte, charger les réglages du nouveau, l'inscrire parmi les coffres récents, faire revenir les onglets que vous aviez laissés. Deux lignes nous intéressent :

```rust crates/engine/src/cmd/file.rs
let resolved = s.access.check_read(&path)?;
…
let index = crate::vault::reindex(s);
```

La première est un gardien. Chaque session reçoit un [`FileAccess`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/io.rs) à sa naissance. La vôtre peut lire tout ce que vous pouvez lire. Celle d'un agent peut être enfermée dans un dossier, et alors aucun chemin n'en sort, pas même par un `..` ou un lien symbolique. La seconde est tout le reste de cette visite.

## 3. La liste des fichiers

[`reindex`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/vault.rs) commence par parcourir les dossiers, avec [`scan_dir_rec`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/io.rs). Les noms qui commencent par un point sont ignorés : `.git`, `.obsidian`, et `.pyrite`, celui de Pyrite lui-même.

Et si un dossier refuse d'être lu ? Les vrais disques en contiennent, ceux d'un autre utilisateur ou du système :

```rust crates/engine/src/io.rs
// `lost+found` at a drive's root, another user's folder, one nested too deep.
Err(e) => crate::log::debug(&format!("vault scan: left out: {e}")),
```

On le laisse de côté, et le coffre s'ouvre. Une porte fermée ne ferme pas la maison.

## 4. Tous les noms d'abord

Avant de lire la moindre note, Pyrite inscrit tous leurs noms :

```rust crates/engine/src/vault.rs
let mut graph = LinkGraph::with_notes(notes.iter().copied());
```

Cela ressemble à un détail, et cela change tout. Supposez qu'on indexe les notes comme elles viennent. *Shop* arrive, avec son lien vers un *Baker* dont personne n'a entendu parler : on le met de côté. *Baker* arrive : il faut refouiller ce qu'on a mis de côté. La première version était plus maladroite encore : à chaque nouvelle note, elle recalculait tous les rétroliens du coffre. Cinq mille notes prenaient près de six minutes ; elles prennent maintenant une demi-seconde. Quand tous les noms sont connus d'avance, un lien trouve sa note du premier coup, toujours.

## 5. Lire, sur tous les cœurs

Maintenant, la partie longue : ouvrir chaque fichier, y trouver les liens, les étiquettes, les titres et les propriétés.

```rust crates/engine/src/vault.rs
let read = crate::parallel::map(&notes, &|note: &&VaultPath| {
```

[`map`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/parallel.rs) coupe la liste en autant de parts que l'ordinateur a de cœurs, seize au plus, les lit côte à côte, et rend les réponses dans l'ordre de la liste. On en a le droit parce que [`read_note`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/graph.rs) n'a besoin que du texte qu'on lui donne : elle ne regarde ni l'index, ni les autres notes ([Partager le travail](../Carnet/Partager%20le%20travail.md)). C'est pourquoi elle dit que *Shop* nomme *Baker*, et pas de quelle note il s'agit. Elle ne peut pas le savoir.

Un fichier illisible reste une note : il a un nom, donc les liens vers lui mènent quelque part.

## 6. L'index, une note à la fois

Ce qui a été lu est ensuite rangé dans l'index par un seul ouvrier, note après note. [`LinkGraph`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/graph.rs) est un ensemble d'annuaires, et chacun répond tout de suite à une question :

| Annuaire | Sa question |
|---|---|
| `by_name` | quelles notes s'appellent *Baker* ? |
| `outgoing` | vers quoi *Shop* renvoie-t-elle ? |
| `incoming` | qui renvoie à *Baker* ? |
| `tags` | quelles notes portent `#shop` ? |

[`LinkGraph::resolve_links`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/graph.rs) passe du deuxième au troisième. *Shop* renvoie à *Baker*, *Baker* est la note `People/Baker.md`, donc *Shop* s'ajoute à celles qui la mentionnent :

```rust crates/engine/src/graph.rs
for target in &new {
    self.incoming.entry(target.clone()).or_default().insert(source.clone());
}
```

Voilà ce que nous étions venus chercher. Un rétrolien n'est écrit nulle part. C'est un lien, lu par l'autre bout.

## 7. Deux notes du même nom

Et s'il y a un `People/Baker.md` et un `Jobs/Old/Baker.md` ? Obsidian choisit le chemin le plus court, et un coffre doit vouloir dire la même chose dans les deux programmes. Les notes d'un même nom sont donc gardées dans cet ordre, et [`LinkGraph::resolve`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/graph.rs) prend la première :

```rust crates/engine/src/graph.rs
self.by_path.get(t).or_else(|| self.by_name.get(t).and_then(|v| v.first()))
```

(Un lien écrit avec son dossier, `[[People/Baker]]`, se trouve dans `by_path`, et il n'y a plus de doute.)

## 8. Rester juste

L'index vit en mémoire, et nulle part ailleurs. Aucun fichier de votre coffre ne le contient, donc aucun ne peut être périmé, ni gêner votre synchronisation. Le prix à payer est de le reconstruire à chaque démarrage ; c'est le cinquième de seconde qui rend cela acceptable.

Il doit ensuite suivre ce qui se passe :

- **Vous enregistrez une note.** Elle seule est relue, comme à la fin d'[Une lettre arrive sur le disque](Une%20lettre%20arrive%20sur%20le%20disque.md).
- **Un autre programme touche au coffre.** Quand vous revenez dans la fenêtre, elle lance `vault.refresh`. Les dossiers sont listés de nouveau, et seuls les fichiers dont la date ou la taille a changé sont lus ([`reindex_changed`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/disk.rs)).
- **Une note apparaît.** Les liens qui attendaient son nom la trouvent. Un annuaire de plus, `by_key`, sait qui l'avait écrit.

## Voyez par vous-même

La ligne de commande montre l'index sans aucune fenêtre. Qui renvoie à la page anglaise du mode immédiat, dans ce coffre-ci ?

```text
cargo run -p pyrite-cli -- --verbose run --vault docs/code --cmd 'link.showBacklinks={"path":"Notions/Immediate mode.md"}'
```

Elle répond en JSON, comme elle le ferait à un agent :

```text
[pyrite] vault.open {"path":"docs/code"} 4.32 ms ok
[pyrite] link.showBacklinks {"path":"Notions/Immediate mode.md"} 0.16 ms ok
{
  "backlinks": [
    "Carnet/Le mode immédiat.md",
    "Start here.md",
    …
```

La page française est du nombre, alors que son texte ne parle jamais de l'autre : le lien est dans ses propriétés, et un lien y est un lien.

Puis cassez quelque chose. Dans `add_note` (`crates/engine/src/graph.rs`), enlevez la ligne qui commence par `list.sort_by(|a, b|` et lancez `cargo test -p pyrite-engine graph`. Un test échoue, `incremental_backlinks_match_a_full_rebuild` : il ajoute une note au chemin plus court que son homonyme, et s'attend à ce que les liens passent à elle.

## Les tests qui tiennent tout cela

- [`an_unreadable_folder_leaves_the_vault_readable`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/io.rs) : l'étape 3
- [`confinement_refuses_paths_outside_the_roots`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/io.rs) : le gardien de l'étape 2
- [`indexing_thousands_of_notes_is_fast`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/graph.rs) : l'étape 4, née du coffre qui prenait des minutes
- [`results_keep_the_order_of_the_items`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/parallel.rs) : l'étape 5
- [`refresh_follows_outside_changes`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/disk.rs) : l'étape 8
