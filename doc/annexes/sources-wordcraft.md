# Sources : d'où vient chaque règle

La Méthode Forge est extraite du dépôt *WordCraft* (traitement de texte en Rust, alpha, octobre
2026). Cette table relie chaque principe aux fichiers de WordCraft qui l'appliquent, pour qui
voudrait voir la pratique à grande échelle. Les chemins sont relatifs à la racine de ce dépôt.

| Principe | Dans la méthode | Dans WordCraft |
|---|---|---|
| Règles des agents, protocole de session | [templates/07](../templates/07-docs-projet.md) `AGENTS.md`, [process/protocole-agent-autonome.md](../process/protocole-agent-autonome.md) | `AGENTS.md`, `CLAUDE.md` (identique) ; `plan/` local (ignoré par git) |
| Ne jamais planter | [doc/01](../doc/01-never-crash.md) | `AGENTS.md` § Never crash ; `#![deny(...)]` en tête des crates (ex. `crates/engine/src/lib.rs`) ; `clippy.toml` ; `crates/engine/src/tests.rs::hostile_params_never_panic` |
| Filet anti-panique et retour arrière | [doc/04](../doc/04-session-undo-transactions.md) | `crates/engine/src/session.rs` (`Session::run` : instantané, `catch_unwind`, restauration) |
| Couches vérifiées | [doc/02](../doc/02-architecture-en-couches.md), [templates/02](../templates/02-xtask.md) | `xtask/src/layers.rs` (table, violations, tests) ; `docs/architecture.md` |
| Tout est une commande | [doc/03](../doc/03-tout-est-commande.md) | `crates/engine/src/lib.rs` (`CommandSpec`, `Registry`, `p::*`) ; `crates/engine/src/cmd/*.rs` (≈ 50 modules, 433 commandes) ; `ui.*` dans `crates/ui-egui/src/lib.rs` |
| Modèle partagé par `Arc` | [doc/04](../doc/04-session-undo-transactions.md) | `docs/architecture.md` § Data flow (« blocks are Arc-shared, so snapshots are cheap ») |
| Salle blanche, actifs | [doc/05](../doc/05-clean-room-et-actifs.md) | `AGENTS.md` § Assets, § Clean room ; `ATTRIBUTION.md` ; `xtask/src/assets.rs` ; `crates/ui-egui/src/icons.rs` (icônes en code) ; `crates/fonts/src/word.rs` (substituts métriques) ; `crates/engine/src/sample.rs` |
| Parité mesurée | [doc/06](../doc/06-parite-mesuree.md) | `crates/engine/src/catalog.rs` (`CATALOG`, `parity`, `parity_floor`) ; `xtask/src/parity.rs` ; `docs/parity-checklist.md` (généré) ; `docs/target-app-parity.md` (profondeur, préparation, abattements, calibration des heures) |
| Pilotage | [doc/07](../doc/07-pilotage-par-agents.md), [templates/05](../templates/05-crate-agent.md) | `docs/control-protocol.md` (clés, limites, méthodes) ; `docs/mcp.md` (outils, confinement, auteur) ; `crates/mcp`, `crates/control-key`, `crates/ui-egui/src/control.rs` ; `apps/wordcraft-cli` |
| Captures sans écran | [doc/07](../doc/07-pilotage-par-agents.md), [doc/11](../doc/11-ui-mince.md) | `crates/ui-egui/examples/ui_shot.rs` (egui_kittest + wgpu) |
| Comportement figé par des tests | [doc/08](../doc/08-strategie-de-tests.md) | `docs/typing-parity.md` ↔ `crates/engine/src/tests_typing.rs` |
| Outillage xtask, porte unique | [doc/09](../doc/09-outillage-xtask-ci.md) | `xtask/src/main.rs` (`ci`, `wasm`, `corpus`, `stats`, `parity`, `visual-diff`, `ico`, `version`) ; `.cargo/config.toml` |
| Documents de progression | [doc/10](../doc/10-docs-de-progression.md), [templates/07](../templates/07-docs-projet.md) | `ROADMAP.md`, `docs/gaps.md`, `docs/roadmap.md` (porte alpha, jalons), `docs/*-parity.md` ; standard « progress-docs » partagé entre projets frères |
| Interface mince, thème | [doc/11](../doc/11-ui-mince.md) | `crates/ui-egui` (`theme::Tokens`, ruban, keytips, palette, i18n) |
| Sauvegarde atomique, récupération, journaux | [doc/12](../doc/12-persistance-et-recuperation.md) | `crates/engine/src/io/safe_save.rs` ; `docs/recovery.md` ; `crates/engine/src/recovery*` ; README § Logs ; `apps/wordcraft/src/logging.rs` |
| Performance | [doc/13](../doc/13-performance.md) | README (« 1.4 ms » de relayout sur 188 pages) ; `crates/ui-egui/examples/perf_probe.rs` |
| Multiplateforme, publication | [doc/14](../doc/14-multiplateforme-wasm-release.md) | `packaging/` (macOS, Windows, Linux, web) ; `.github/workflows/` ; README § Downloads et dépannage |
| Sécurité | [doc/15](../doc/15-securite.md) | `docs/control-protocol.md` § Keys ; `docs/mcp.md` § Confining file access ; `crates/engine/src/file_access.rs` |
| Crédits des contributeurs | [process/phase-5](../process/phase-5-release-et-maintenance.md) | `contributors/people.toml`, `contributors/contributors.json`, `docs/contributors.md` |

## Ce que la méthode ajoute ou change par rapport à WordCraft

| Point | WordCraft | Méthode Forge | Pourquoi |
|---|---|---|---|
| Indexation | interdite par la règle écrite | interdite **par lint** (`clippy::indexing_slicing`) | une règle vérifiée par outil ne dépend pas de la vigilance |
| Exemples de commandes | non | champ `example` testé (exemple réussit, Undo restaure, Redo réapplique) | documentation fiable pour les agents et test de structure de plus |
| Fichiers dans les tests anti-panique | commandes `file.*` exclues | toutes fuzzées, avec `FileAccess::deny_all()` | aucune commande hors du filet |
| Docs de progression | standard écrit | `cargo xtask docs` vérifie statut, historique et liens | la forme ne dérive pas |
| Fichier de parité | régénéré à la main | `cargo xtask parity --check` dans `ci` | les chiffres ne dérivent pas du code |
| Étape sans effet | (étape d'annulation possible) | détectée par `Arc::ptr_eq`, retirée | pas d'étape d'annulation vide |
| `--skip` en local | non | `ci --skip wasm` (affiché, jamais en CI) | poste sans cible wasm |
| Ligne « Change » des docs | accumule les « previously … » | courte ; l'historique sert à ça | lisibilité |
