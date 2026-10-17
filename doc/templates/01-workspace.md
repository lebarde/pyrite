# 01 · Le workspace

Les fichiers racine d'un projet Forge : le workspace Cargo, les lints, le formatage, l'alias
`cargo xtask`, la toolchain et le `.gitignore`. Voir [`../doc/02-architecture-en-couches.md`](../doc/02-architecture-en-couches.md)
et [`../doc/01-never-crash.md`](../doc/01-never-crash.md) pour le pourquoi.

Points clés :

- `members = ["crates/*", "apps/*", "xtask"]` : une nouvelle crate est prise automatiquement,
  mais `cargo xtask layers` refusera tant qu'elle n'est pas enregistrée dans sa couche.
- `unsafe_code = "forbid"` pour tout le workspace ; chaque crate hérite par `[lints] workspace = true`.
- **Ne jamais mettre `panic = "abort"`** dans un profil : le filet de sécurité de
  `Session::run` (`catch_unwind`) cesserait de fonctionner.
- Les dépendances sont déclarées une fois dans `[workspace.dependencies]` ; les crates écrivent
  `serde = { workspace = true }`.

<!-- file: Cargo.toml -->
````toml
[workspace]
resolver = "3"
members = ["crates/*", "apps/*", "xtask"]

[workspace.package]
version = "0.1.0"
edition = "2024"
license = "MIT OR Apache-2.0"
rust-version = "1.88"

[workspace.dependencies]
# internal crates, one per layer (see xtask/src/layers.rs)
{{app}}-geom = { path = "crates/geom" }
{{app}}-model = { path = "crates/model" }
{{app}}-formats = { path = "crates/formats" }
{{app}}-engine = { path = "crates/engine" }
{{app}}-agent = { path = "crates/agent" }

# foundation (every new dependency: pure Rust, permissive licence, recorded in the PR)
serde = { version = "1", features = ["derive", "rc"] }
serde_json = "1"
thiserror = "2"
log = "0.4"
getrandom = "0.3"
proptest = "1"

[workspace.lints.rust]
unsafe_code = "forbid"

[workspace.lints.clippy]
dbg_macro = "warn"
todo = "warn"
too_many_arguments = "allow"
type_complexity = "allow"

# Fast enough debug builds for interactive testing; dependencies optimised.
[profile.dev]
opt-level = 1

[profile.dev.package."*"]
opt-level = 2

[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 16
# Never `panic = "abort"`: Session::run turns an escaped panic into an error and restores the
# document; abort would turn it into lost work.
````

<!-- file: clippy.toml -->
````toml
# Tests may unwrap, expect, panic and index: a failing test *should* stop loudly.
allow-unwrap-in-tests = true
allow-expect-in-tests = true
allow-panic-in-tests = true
allow-indexing-slicing-in-tests = true
````

<!-- file: rustfmt.toml -->
````toml
max_width = 120
use_small_heuristics = "Max"
````

<!-- file: .cargo/config.toml -->
````toml
[alias]
xtask = "run --quiet --package xtask --"
````

<!-- file: rust-toolchain.toml -->
````toml
# Read by rustup (ignored by toolchains installed otherwise, e.g. Nix: install the same yourself).
[toolchain]
channel = "stable"
components = ["rustfmt", "clippy"]
targets = ["wasm32-unknown-unknown"]
````

<!-- file: .gitignore -->
````text
/target
/target-*/
/dist
*~
.DS_Store

# Local-only working notes of the owner and agents (plan, status, observations of the
# reference application). Never committed: see AGENTS.md § Clean room.
/plan/

# Test corpora (real-world files that may not be redistributed). Tests skip when absent.
/corpus/
````

<!-- file: LICENSE-NOTE.md -->
````markdown
# Licence

Choosing the licence is the owner's decision (see AGENTS.md § Decisions that belong to the
owner). The workspace declares `MIT OR Apache-2.0`, the usual choice in the Rust ecosystem;
if you keep it, add `LICENSE-MIT` and `LICENSE-APACHE` with their standard texts and delete
this file. If you choose another licence, change `license` in `Cargo.toml` too.
````
