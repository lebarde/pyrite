# 02 · Une architecture en couches, vérifiée par un outil

> Une crate ne dépend que de crates des couches **strictement inférieures**. Rien sous
> l'interface ne dépend d'une boîte à outils graphique. La règle est vérifiée à chaque commit
> par `cargo xtask layers`, pas par la vigilance.

## Pourquoi

- **Remplaçabilité** : l'interface (L6) peut changer de boîte à outils, le moteur reste.
- **Testabilité** : tout ce qui est sous L6 se teste sans fenêtre, en millisecondes.
- **Portabilité** : le moteur compile pour le web (wasm) parce qu'il ne touche ni au fenêtrage,
  ni au disque, ni aux fils système.
- **Pilotabilité** : la CLI, le canal de contrôle et MCP réutilisent le moteur tel quel.
- **Travail parallèle** : des agents différents possèdent des crates différentes sans se
  marcher dessus ([process/travail-parallele.md](../process/travail-parallele.md)).
- **Compilation** : une crate basse modifiée ne recompile pas tout ; une crate haute modifiée
  ne recompile pas le bas.

## Les couches génériques

| Couche | Rôle | Exemples (traitement de texte) | Exemples (autre domaine) |
|---|---|---|---|
| **L0** fondations | unités, géométrie, petits utilitaires purs | points, twips, rectangles | couleurs, temps (timecode), échantillons |
| **L1** modèle | le document et ses primitives d'édition ; ressources de base | paragraphes, styles ; polices, mise en forme du texte | calques et pixels ; pistes et clips ; cellules et formules |
| **L2** algorithmes et formats | ce qui transforme le modèle ; lecture/écriture de fichiers | saut de ligne, pagination ; DOCX, ODT, RTF | moteur de calcul ; PSD, EDL ; XLSX, CSV |
| **L3** rendu et export | du modèle mis en page vers des pixels ou un fichier final | rastériseur, PDF | composition GPU, encodage vidéo |
| **L4** moteur | la `Session`, l'annulation, le **registre de commandes**, le catalogue, l'aiguillage des E/S | `engine` | identique |
| **L5** intégrations | ce qui pilote le moteur de l'extérieur | canal de contrôle, MCP, intégration Zotero | MCP, plug-ins |
| **L6** interface | la fenêtre, mince et remplaçable | egui | egui, autre |
| apps | les binaires qui assemblent les couches | bureau, CLI, web | identique |

Règles complémentaires :

- **Pas de dépendance latérale** dans une même couche, sauf chaîne explicite déclarée
  (`INTRA_LAYER_ORDER` dans `xtask/src/layers.rs`, par exemple `model` → `fonts` si le
  modèle a besoin des métriques).
- **Les apps sont exemptées** : elles assemblent tout.
- **Les dépendances de développement comptent aussi** : un test de L0 qui dépendrait de L4
  ferait remonter la flèche.
- **Toute nouvelle crate doit être enregistrée** dans la table, sinon l'outil échoue :
  personne n'ajoute une crate « en passant ».
- **Seul `engine::io` touche au système de fichiers.** Les formats (L2) prennent et rendent
  des octets ; les commandes passent par `io` (test `command_modules_never_touch_the_file_system`).
  C'est ce qui permet de confiner un agent à un dossier en un seul endroit.

## L'outil : `cargo xtask layers`

Code complet : [`templates/02-xtask.md`](../templates/02-xtask.md) (`xtask/src/layers.rs`).

Principe : `cargo metadata --no-deps` donne la liste des crates du workspace et de leurs
dépendances ; une table associe chaque crate à sa couche ; l'outil signale quatre violations :

| Violation | Exemple |
|---|---|
| crate non enregistrée | `sheetcraft-charts : unknown workspace crate; register it` |
| dépendance vers le haut ou latérale | `sheetcraft-model (L1) -> sheetcraft-engine (L4)` |
| boîte à outils graphique sous L6 | `sheetcraft-engine (L4) depends on UI crate egui` |
| (option) crate « autonome » qui dépend du workspace | pour les petites crates partagées entre apps |

Le moteur de règles travaille sur un petit modèle de données indépendant de `cargo metadata`,
pour être testé unitairement (`clean_downward_graph_passes`, `upward_dev_dependency_is_flagged_too`…).

## Organisation des sources

```text
Cargo.toml                 workspace : membres, dépendances partagées, lints
crates/<couche>/           une crate par responsabilité, préfixe commun : {{app}}-geom, {{app}}-model…
apps/<binaire>/            {{app}} (bureau), {{app}}-cli, {{app}}-web
xtask/                     l'outillage
docs/                      les documents de progression (committés)
plan/                      les notes locales (ignorées par git)
```

- Un **préfixe commun** (`sheetcraft-`) pour toutes les crates : l'outil de couches s'en sert,
  et on reconnaît les crates internes d'un coup d'œil.
- Les dépendances externes sont déclarées **une fois** dans `[workspace.dependencies]`.
- Une crate par **responsabilité**, pas par fichier : WordCraft a 15 crates pour 89 000 lignes.
  Découper quand une crate a deux raisons de changer, ou quand une partie doit compiler pour
  wasm et l'autre non.

## Choisir les dépendances

- **Rust pur** de préférence (portabilité, wasm, compilation croisée). Une dépendance C est
  une décision du propriétaire.
- **Licence permissive** (MIT, Apache-2.0, BSD, Zlib, ISC ; MPL-2.0 au plus). Jamais GPL/LGPL/AGPL.
- **Maintenue**, raisonnablement petite, sans `unsafe` superflu dans son API.
- La raison est écrite dans la PR, et le cas échéant en commentaire dans `[workspace.dependencies]`
  (WordCraft le fait : « WOFF / WOFF2 web fonts… pure Rust (MIT) »).
- `cargo deny` (licences, avis de sécurité, doublons) est un bon ajout à `cargo xtask ci`
  quand le projet grandit.

## Faire évoluer l'architecture

1. Écrire le changement dans `docs/architecture.md` (et `plan/architecture.md` pour le détail).
2. Mettre à jour la table de `layers.rs` dans le **même** commit que la nouvelle crate.
3. Si une règle doit être assouplie (chaîne intra-couche), l'écrire avec sa raison ; ne jamais
   désactiver le contrôle.

## Liste de contrôle

- [ ] La nouvelle crate est dans `TABLE` avec sa couche.
- [ ] Elle ne dépend que de couches inférieures (dev-dependencies comprises).
- [ ] Elle ne touche ni au disque ni à l'interface si elle est sous L4/L6.
- [ ] `cargo xtask layers` et `cargo xtask wasm` passent.
