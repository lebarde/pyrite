# 09 · L'outillage : `cargo xtask` et l'intégration continue

> Tout l'outillage du projet est un binaire Rust du workspace. Une seule commande,
> `cargo xtask ci`, est **la** porte avant chaque commit ; la CI lance exactement la même, sur
> les trois systèmes de bureau, sans rien sauter.

## Pourquoi `xtask`

Le motif [cargo-xtask](https://github.com/matklad/cargo-xtask) : un crate `xtask/` et un alias
`xtask = "run --package xtask --"` dans `.cargo/config.toml`. Avantages par rapport aux
Makefile et scripts shell/Python :

- **Même langage que le projet** : les agents et les contributeurs le lisent et le modifient
  sans changer de contexte ; il se teste unitairement (`layers.rs` a ses tests).
- **Portable** : la même commande sur macOS, Windows, Linux, en CI.
- **Aucune installation** au-delà de Rust.
- **Il peut lire le projet** : `cargo metadata`, le registre de commandes (via la CLI), les docs.

## Les commandes

Code complet : [`templates/02-xtask.md`](../templates/02-xtask.md).

| Commande | Vérifie | Échoue si |
|---|---|---|
| `fmt` (dans `ci`) | `cargo fmt --all -- --check` | un fichier n'est pas formaté |
| `clippy` (dans `ci`) | `cargo clippy --workspace --all-targets -- -D warnings` | un avertissement, dont les lints anti-panique |
| `test` (dans `ci`) | `cargo test --workspace` | un test échoue |
| `assets` | chaque actif suivi par git a sa ligne dans `ATTRIBUTION.md` | un actif n'est pas attribué ; **ou** `git ls-files` échoue (une liste vide ne doit pas « passer ») |
| `layers` | le graphe des crates | dépendance montante/latérale, interface sous L6, crate non enregistrée |
| `docs` | ligne de statut et historique des docs de progression ; liens relatifs | un doc sans statut/historique, un lien cassé |
| `parity [--check]` | `docs/parity-checklist.md` régénéré depuis le code | (`--check`) le fichier committé est périmé |
| `wasm` | `cargo check --target wasm32-unknown-unknown` des crates L0–L4 et de l'interface | une crate ne compile plus pour le web |
| `stats` | lignes, tests, commandes par crate | — (donne les chiffres « mesurés » des docs) |

`cargo xtask ci` enchaîne fmt → clippy → test → assets → layers → docs → parity → wasm, s'arrête
au premier échec et affiche un résumé (`ok` / `FAIL` / `SKIP`). `--skip wasm` existe pour un
poste sans la cible wasm ; il est affiché comme « local only: CI never skips ».

### Idées d'ajouts selon le projet

| Commande | Pour |
|---|---|
| `deny` | `cargo deny check` : licences des dépendances, avis de sécurité, doublons |
| `corpus [--download]` | télécharger des corpus de test libres dans `corpus/` (ignoré par git) |
| `visual-diff a.pdf b.pdf out/` | comparer deux rendus page par page (WordCraft : SSIM, sauts de ligne, décalages) |
| `version X.Y.Z` | changer la version partout de façon cohérente |
| `ico` / `icons` | fabriquer les icônes d'application à partir de PNG originaux |
| `i18n` | vérifier que chaque catalogue de traduction a toutes les clés |
| `bench` | lancer les bancs d'essai et comparer aux budgets |

Règle pour l'outillage lui-même : il peut échouer bruyamment, mais **par `Result`**, avec un
message qui dit quoi faire (« register it in xtask/src/layers.rs TABLE », « run `cargo xtask
parity` and commit it »).

## La CI

Template : [`templates/08-ci-github.md`](../templates/08-ci-github.md).

```yaml
strategy:
  matrix:
    os: [ubuntu-latest, macos-latest, windows-latest]
steps:
  - uses: actions/checkout@v4
  - uses: dtolnay/rust-toolchain@stable
    with: { components: "rustfmt, clippy", targets: wasm32-unknown-unknown }
  - uses: Swatinem/rust-cache@v2
  - run: cargo xtask ci
```

- **Même commande qu'en local** : pas de logique spécifique à la CI qui dériverait.
- **Trois OS** : les chemins, les fins de ligne, les permissions de fichiers et le renommage
  atomique diffèrent ; c'est là qu'on les découvre.
- Jobs supplémentaires **seulement quand les fichiers concernés changent** (WordCraft : FreeBSD
  et Windows ARM64 sur les fichiers de build ; lint des scripts d'empaquetage).
- **Publication** sur une branche dédiée (`release`) : construction signée de tous les
  paquets ([doc/14](14-multiplateforme-wasm-release.md)).

## Discipline de commit

- `cargo xtask ci` vert **avant chaque commit**. Pas d'exception « je corrigerai au suivant ».
- **Un commit par arc de travail qui compile**, avec l'identifiant de tâche :
  `M2.1: line spacing dialog`, `G4: atomic save on Windows`, `fix #1440: non-UTF-8 file names`.
- Les docs, le catalogue régénéré et les tests sont **dans le même commit** que le code.
- Ne jamais committer `plan/`, `corpus/`, des captures de la référence, des secrets.

## Toolchain

- `rust-toolchain.toml` fixe le canal (`stable`), les composants (`rustfmt`, `clippy`) et la
  cible wasm pour les utilisateurs de rustup.
- `rust-version` dans le workspace fixe la version minimale supportée ; montez-la
  délibérément (une version de clippy plus récente peut ajouter des lints : le squelette a été
  validé avec clippy 1.98).
- Édition 2024 (`let … else`, `if let … &&` chaînés).

## Liste de contrôle

- [ ] `cargo xtask ci` vert localement.
- [ ] La CI lance `cargo xtask ci` sans `--skip`.
- [ ] Tout nouvel outil de vérification est une sous-commande `xtask` testée, et ajouté à `ci` s'il est rapide.
