# Nouvelle crate

Doctrine : [doc/02](../doc/02-architecture-en-couches.md)

- [ ] Une seule responsabilité ; nom `<app>-<rôle>` ; dossier `crates/<rôle>` (ou `apps/` pour un binaire)
- [ ] Couche choisie ; enregistrée dans `xtask/src/layers.rs` `TABLE` (et `INTRA_LAYER_ORDER` si chaîne intra-couche justifiée)
- [ ] Ne dépend que de couches inférieures, dev-dependencies comprises ; aucune boîte à outils graphique sous L6
- [ ] `Cargo.toml` : `version.workspace`, `edition.workspace`, `license.workspace`, `[lints] workspace = true` ; dépendances via `[workspace.dependencies]`
- [ ] `lib.rs` commence par la doc de la crate et le bloc `#![deny(clippy::unwrap_used, …, clippy::indexing_slicing)]`
- [ ] Type d'erreur propre (`thiserror`) ; aucune panique
- [ ] Compile pour wasm si L0–L4 (`cargo xtask wasm`)
- [ ] Tests (dont propriétés si elle analyse des entrées)
- [ ] `docs/architecture.md` et la table de `AGENTS.md` mises à jour dans le même commit
