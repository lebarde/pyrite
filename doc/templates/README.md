# Templates : le squelette complet d'un projet Forge

Chaque fichier `NN-*.md` de ce dossier contient des fichiers prêts à l'emploi, balisés
`<!-- file: chemin -->` (format décrit dans [`../outils/scaffold.md`](../outils/scaffold.md)).
Ensemble, ils forment un workspace Rust **qui compile et passe toutes ses portes** dès la
génération : `cargo xtask ci` vert (fmt, clippy `-D warnings`, tests, actifs, couches,
docs, parité, wasm ; 55 tests, 57 avec l’interface). Ce squelette a été validé de bout en bout avant d'être écrit ici.

## Contenu

| Template | Fichiers produits | Couche |
|---|---|---|
| [`01-workspace.md`](01-workspace.md) | `Cargo.toml`, `clippy.toml`, `rustfmt.toml`, `.cargo/config.toml`, `rust-toolchain.toml`, `.gitignore`, `LICENSE-NOTE.md` | racine |
| [`02-xtask.md`](02-xtask.md) | `xtask/` : `ci`, `layers`, `assets`, `docs`, `parity`, `wasm`, `stats` | outillage |
| [`03-crates-fondations.md`](03-crates-fondations.md) | `crates/geom` (L0), `crates/model` (L1), `crates/formats` (L2) | L0–L2 |
| [`04-crate-engine.md`](04-crate-engine.md) | `crates/engine` : `Session`, registre, 30 commandes, catalogue, E/S sûres, tests de structure et de comportement | L4 |
| [`05-crate-agent.md`](05-crate-agent.md) | `crates/agent` : protocole, canal de contrôle à clé, serveur MCP | L5 |
| [`06-app-cli.md`](06-app-cli.md) | `apps/{{app}}-cli` + tests de bout en bout | app |
| [`07-docs-projet.md`](07-docs-projet.md) | `AGENTS.md`, `CLAUDE.md`, `README.md`, `ROADMAP.md`, `ATTRIBUTION.md`, `docs/*.md`, `plan/*.md` | docs |
| [`08-ci-github.md`](08-ci-github.md) | `.github/workflows/ci.yml`, modèles de PR et de tickets | CI |
| [`optional/09-ui-egui.md`](optional/09-ui-egui.md) | `crates/ui` (L6, egui) + `apps/{{app}}` (fenêtre de bureau) | L6, app |

## Amorcer un projet (15 minutes)

```sh
# 1. L'outil de génération (une fois)
awk '/^## Le code/{s=1} s&&/^````rust/{f=1;next} f&&/^````$/{exit} f' methode/outils/scaffold.md > /tmp/scaffold.rs
rustc --edition 2021 -O /tmp/scaffold.rs -o /tmp/scaffold

# 2. Le projet (ajoutez --with-optional pour l'interface egui)
/tmp/scaffold methode/templates ~/dev/sheetcraft --app sheetcraft --name SheetCraft \
    --target "Reference Spreadsheet 16"

# 3. Les portes, puis le premier commit
cd ~/dev/sheetcraft
git init
cargo fmt --all                 # réajuste les lignes à la longueur de votre nom
cargo xtask parity              # génère docs/parity-checklist.md
git add -A
cargo xtask ci                  # tout doit être vert
git commit -m "M0.1: skeleton from the Forge templates"
```

Prérequis : Rust stable ≥ 1.88 avec `rustfmt`, `clippy` et la cible `wasm32-unknown-unknown`
(`rustup target add wasm32-unknown-unknown`), et `git` (le contrôle des actifs liste les
fichiers avec `git ls-files`).

## Ensuite

Le squelette est un **exemple qui marche**, pas votre produit. Les étapes suivantes sont dans
[`../process/phase-1-squelette.md`](../process/phase-1-squelette.md) :

1. Remplir `crates/engine/src/catalog.rs` avec **toutes** les fonctions du logiciel de
   référence (passe d'observation), fixer `PARITY_FLOOR`.
2. Remplacer le modèle de démonstration (`crates/model`) par celui de votre domaine, en gardant
   ses règles (positions vérifiées, `Arc`, plafonds, proptest).
3. Remplacer les commandes de démonstration par les vôtres, une à une, avec la
   [recette de fonctionnalité](../process/recette-fonctionnalite.md).
4. Ajouter les couches manquantes (L2 mise en page/algorithmes, L3 rendu/export) en les
   enregistrant dans `xtask/src/layers.rs`.

## Maintenir les templates

Si vous améliorez un template, validez-le comme il l'a été : générez un projet de test avec un
nom de 7 lettres, lancez `cargo fmt --all && cargo xtask ci`, puis reportez les fichiers formatés
dans le template.
