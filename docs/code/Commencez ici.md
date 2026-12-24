---
tags: [pyrite, code]
english: "[[Start here]]"
---
Le code de Pyrite, à visiter comme un bâtiment : entrez, suivez une chose de salle en salle, sortez quand vous voulez. Ce dossier est un coffre : ouvrez-le dans Pyrite (`cargo run -p pyrite -- --vault docs/code`), et les rétroliens et le graphe vous aideront à vous repérer. Il se lit aussi sur GitHub. [In English](Start%20here.md).

## Le bâtiment

Chaque partie ne peut se servir que de celles d'en dessous, et `cargo xtask layers` le vérifie. Vous pouvez donc vous arrêter à n'importe quel étage et ignorer ce qu'il y a au-dessus.

```mermaid
flowchart TB
apps["apps : l'application de bureau, les téléphones, le web, la ligne de commande"] --> ui["ui : la fenêtre"]
apps --> agent["agent : la porte des programmes (MCP, canal de contrôle)"]
ui --> engine["engine : la session, ses commandes, le coffre"]
agent --> engine
engine --> render["render : une ligne de Markdown devient des morceaux mis en forme"]
engine --> formats["formats : les fichiers lus et écrits"]
engine --> style["style : le CSS des thèmes"]
render --> model["model : la note, une liste de lignes"]
formats --> model
```

Les autres crates (formules, diagrammes, terminal, assistant…) sont accrochées à ces étages ; [architecture.md](https://github.com/lebarde/pyrite/blob/main/docs/architecture.md), en anglais, les cite toutes. (Une *crate* est un morceau de programme que Rust compile à part : ici, une pièce du bâtiment.)

## Quatre choses à retenir

- **Une seule porte.** La fenêtre ne décide de rien sur vos notes. Elle transforme ce que vous faites en *commande*, un nom et ses paramètres, et la confie au moteur. Les menus, les touches, la souris, la ligne de commande et un agent d'IA frappent tous à [`Session::run`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/session.rs) : chaque promesse tenue là l'est pour tous.
- **Le texte fait foi.** Un titre, une tâche, un lien sont déduits du Markdown à chaque fois, jamais rangés à côté.
- **Ce qui vient du dehors peut être faux.** Fichiers, paramètres, agents : pas de plantage, pas de boucle sans fin. Le test `hostile_params_never_panic` jette n'importe quoi à chaque commande.
- **Une image coûte ce qui est à l'écran**, pas ce qui est dans le coffre.

## Les visites

Chacune prend une dizaine de minutes, le code ouvert à côté. Les noms et les extraits sont les vrais.

| Visite | Ce qu'elle montre |
|---|---|
| [Un clic devient une action](Visites/Un%20clic%20devient%20une%20action.md) | la fenêtre, la porte, une commande |
| [Une lettre arrive sur le disque](Visites/Une%20lettre%20arrive%20sur%20le%20disque.md) | comment une note change, se redessine, et s'enregistre sans jamais se perdre |
| [Un coffre s'ouvre](Visites/Un%20coffre%20s'ouvre.md) | comment Pyrite sait qui renvoie à qui, sans l'écrire nulle part |
| [Une ligne devient des pixels](Visites/Une%20ligne%20devient%20des%20pixels.md) | le Markdown lu, un thème appliqué, les lettres placées et peintes |
| [Un agent demande](Visites/Un%20agent%20demande.md) | comment un programme pilote Pyrite, et ce qui le retient |

## Le carnet

Vous savez programmer, mais pas en Rust ? En Rust, mais sans connaître egui ? Chaque visite renvoie aux notions dont elle a besoin, une demi-page chacune :

- [Le mode immédiat](Carnet/Le%20mode%20imm%C3%A9diat.md) : pourquoi vous ne trouverez aucun bouton
- [Demander, ne pas faire](Carnet/Demander,%20ne%20pas%20faire.md) : comment une règle de Rust a donné sa forme à la fenêtre
- [Octets et caractères](Carnet/Octets%20et%20caract%C3%A8res.md) : pourquoi une place dans une note est un nombre d'octets
- [Partager au lieu de copier](Carnet/Partager%20au%20lieu%20de%20copier.md) : pourquoi garder toute la note à chaque lettre ne coûte rien
- [Les erreurs sont des valeurs](Carnet/Les%20erreurs%20sont%20des%20valeurs.md) : ce que sont tous ces `?`, et pourquoi un bug n'arrête pas Pyrite
- [Partager le travail](Carnet/Partager%20le%20travail.md) : comment plusieurs cœurs lisent un coffre sans se marcher dessus
- [Des caractères aux glyphes](Carnet/Des%20caract%C3%A8res%20aux%20glyphes.md) : ce que veut dire mettre un texte en page, et pourquoi on garde le résultat
- [Déclarer une seule fois](Carnet/D%C3%A9clarer%20une%20seule%20fois.md) : pourquoi une commande, son formulaire, son aide et ce qu'en lisent les agents ne se contredisent jamais

## Puis-je me fier à ces pages ?

`cargo xtask docs`, qui fait partie des vérifications avant chaque commit, les relit. Une fonction citée ici qui n'existe plus, un extrait qui ne correspond plus à son fichier, une page dont les deux langues ne citent pas le même code : la vérification échoue. Elle ne peut pas dire si l'*explication* est encore juste ; si vous en trouvez une qui ne l'est plus, c'est un bug.

## Et ensuite ?

Ces pages-là sont en anglais.

| Pour comprendre | Lisez |
|---|---|
| Pourquoi un fichier est fait ainsi | ses premières lignes : son rôle, ses raisons, et les tests qui gardent ce qu'il promet (`cargo xtask docs` vérifie qu'ils existent) |
| Pourquoi le code est découpé ainsi | [architecture.md](https://github.com/lebarde/pyrite/blob/main/docs/architecture.md), puis la première page de chaque crate (`cargo doc --no-deps --open`) |
| Les règles pour travailler ici | [AGENTS.md](https://github.com/lebarde/pyrite/blob/main/AGENTS.md) |
| Ce qui est mesuré | [performance.md](https://github.com/lebarde/pyrite/blob/main/docs/performance.md) |
| Ce qui manque | [gaps.md](https://github.com/lebarde/pyrite/blob/main/docs/gaps.md) |
