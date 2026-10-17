# 08 · Stratégie de tests

> Les meilleurs tests sont ceux qu'on n'a pas à écrire pour chaque nouvelle fonctionnalité :
> les **tests de structure** parcourent tout le registre et s'appliquent d'office à chaque
> commande. Les autres tests figent un comportement observé, prouvent une correction ou
> explorent des entrées au hasard.

## La pyramide Forge

```text
                         ┌───────────────────────┐
                         │  captures sans écran  │  interface, mise en page (comparées à l'œil ou par SSIM)
                       ┌─┴───────────────────────┴─┐
                       │  tests d'interface (kittest) │  un clic sur « Bold » lance format.bold
                     ┌─┴───────────────────────────┴─┐
                     │  bout en bout (binaire CLI, MCP) │  codes de sortie, conversions, protocole
                   ┌─┴───────────────────────────────┴─┐
                   │  comportement (parité observée)      │  une ligne de doc = un test
                 ┌─┴───────────────────────────────────┴─┐
                 │  STRUCTURE (sur tout le registre)        │  ← le socle : gratuit pour chaque commande
               ┌─┴───────────────────────────────────────┴─┐
               │  propriétés et entrées hostiles (proptest)   │  modèle, analyseurs, formats
             ┌─┴───────────────────────────────────────────┴─┐
             │  unitaires (fonctions pures, outils xtask)       │
             └─────────────────────────────────────────────────┘
```

## 1. Tests de structure (le socle)

Dans `crates/engine/src/tests.rs` ([template](../templates/04-crate-engine.md)) :

| Test | Garantit, pour **chaque** commande |
|---|---|
| `ids_are_unique_and_namespaced` | identifiant unique, de la forme `domaine.nomEnCamel` |
| `every_command_is_documented` | libellé, emplacement, description des paramètres, exemple JSON valide |
| `shortcuts_are_unique` | aucun raccourci partagé |
| `hostile_params_never_panic` | des paramètres absurdes ne paniquent pas et laissent un document valide |
| `every_example_runs_and_undo_restores` | l'exemple réussit ; Undo restaure exactement ; Redo réapplique |
| `a_failed_command_changes_nothing` | échec = document, sélection et historique inchangés |
| `a_panicking_command_is_contained` | une panique devient une erreur, le document est restauré |
| `a_command_without_effect_leaves_no_undo_step` | pas d'étape d'annulation vide |
| `command_modules_never_touch_the_file_system` | (architecture) seul `io.rs` touche au disque |

Ajoutez-en dès que vous trouvez une propriété **universelle** : « toute commande pure ne
modifie pas le document », « toute commande a une traduction de son libellé », « toute commande
du catalogue a un exemple non vide »… Chaque test de structure ajouté protège toutes les
commandes futures.

## 2. Tests de comportement (la parité observée)

Dans `crates/engine/src/tests_behavior.rs`, un test par ligne de `docs/behavior-parity.md` :

| Entrée | Résultat dans la référence | Test |
|---|---|---|
| Entrée à la fin d'un titre | le nouveau paragraphe est Normal | `enter_at_the_end_of_a_heading_starts_a_normal_paragraph` |

Règles (WordCraft les applique à la frappe, aux listes, à la correction automatique) :

- **Les touches passent par les mêmes commandes que le clavier** (`text.enter`, pas une
  fonction interne) : on teste ce que l'utilisateur vit.
- **Le nom du test est la phrase du comportement**, lisible dans la doc.
- **Doc, comportement et test changent ensemble**, dans le même commit.
- Une **différence volontaire** avec la référence est écrite dans « Known differences », avec
  sa raison.

## 3. Propriétés et entrées hostiles

- `proptest` sur le modèle : suites d'éditions aléatoires → jamais de panique, invariants
  tenus (`random_edits_never_panic`).
- `proptest` sur chaque analyseur (`parse_never_panics`).
- Pour chaque lecteur de format : fichiers vides, tronqués, géants, mauvais encodage, valides
  mais incohérents (`hostile_files_are_errors_not_panics`).
- Fuzzing (`cargo fuzz`) des lecteurs complexes, hors CI, avec les crashs trouvés promus en
  tests de régression.

## 4. Allers-retours de formats

- **Natif** : écrire puis relire donne le même document (`native_round_trip_is_lossless`).
- **Externes** : relire ce qu'on a écrit ; et, pour les formats de la référence, ouvrir dans la
  référence ce qu'on a écrit (observation manuelle, notée dans la doc de parité des formats).
- **Corpus réel** : des fichiers réels (sous licence permettant l'usage) dans `corpus/`
  (ignoré par git) ; les tests qui s'en servent **se sautent proprement** s'il est absent. Le
  manque n° 1 de WordCraft est justement l'absence d'un tel corpus : commencez-le tôt.

## 5. Bout en bout

- La CLI testée comme binaire (`env!("CARGO_BIN_EXE_…")`) : codes de sortie, messages,
  conversions (`tests/cli.rs`).
- Le protocole de contrôle sur une vraie socket locale (clé, JSON invalide, authentification).
- MCP : `initialize`, `tools/list`, `tools/call`, erreurs lisibles.

## 6. Interface

- **egui_kittest** : on construit l'application dans un harnais sans fenêtre, on trouve un
  bouton **par son libellé d'accessibilité** et on clique ; on vérifie la session
  (`clicking_bold_runs_format_bold`). Bonus : l'accessibilité est testée en même temps.
- **Captures sans écran** (wgpu hors écran) pour la revue visuelle et la comparaison avec la
  référence ; éventuellement des captures de référence comparées en CI (SSIM).

## 7. Performance

Des tests de budget (« relayout d'un document de 188 pages < 5 ms ») sous forme de bancs
d'essai (`cargo bench` ou exemples `perf_probe`) lancés régulièrement, pas forcément en CI
(trop bruyant). Voir [doc/13](13-performance.md).

## Règles générales

- **Un correctif sans test de régression n'est pas fini.** Le test échoue avant le
  correctif, passe après.
- **Un test instable est un bogue** : corrigé ou supprimé avec une raison, jamais relancé
  jusqu'à ce qu'il passe. (Le squelette a lui-même corrigé un test réseau qui dépendait d'un
  ordre d'arrivée des paquets.)
- **Les tests ne touchent jamais aux fichiers de l'utilisateur** : session de test avec
  `FileAccess::deny_all()`, dossiers temporaires nommés par le PID, nettoyés.
- **Les tests ne lancent jamais de vraie interface ni de vraie synthèse vocale** sur la machine
  partagée (WordCraft vérifie que le moteur de lecture à voix haute est muet en test).
- **Les tests sont rapides** : la suite entière tourne à chaque commit.
