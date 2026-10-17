# 08 · Intégration continue et modèles GitHub

La CI rejoue **exactement** la porte locale (`cargo xtask ci`), sur les trois systèmes de
bureau, sans rien sauter. Voir [`../doc/09-outillage-xtask-ci.md`](../doc/09-outillage-xtask-ci.md)
et [`../doc/14-multiplateforme-wasm-release.md`](../doc/14-multiplateforme-wasm-release.md).

<!-- file: .github/workflows/ci.yml -->
````yaml
name: ci

on:
  push:
    branches: [main]
  pull_request:

concurrency:
  group: ci-${{ github.ref }}
  cancel-in-progress: true

jobs:
  ci:
    strategy:
      fail-fast: false
      matrix:
        os: [ubuntu-latest, macos-latest, windows-latest]
    runs-on: ${{ matrix.os }}
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
        with:
          components: rustfmt, clippy
          targets: wasm32-unknown-unknown
      - uses: Swatinem/rust-cache@v2
      - name: cargo xtask ci (fmt, clippy, test, assets, layers, docs, parity, wasm)
        run: cargo xtask ci
````

<!-- file: .github/pull_request_template.md -->
````markdown
## What and why

<!-- Task id (M2.3, gap #4) and one paragraph: what changes for the user. -->

## Evidence

- [ ] `cargo xtask ci` passes locally
- [ ] New or changed behaviour has a test (crash fix: a regression test)
- [ ] Behaviour observed in the reference application is written in `docs/behavior-parity.md`
- [ ] Docs updated: the gap in `docs/gaps.md`, the parity doc, the progress log in `ROADMAP.md`,
      status lines and revision histories; `cargo xtask parity` run
- [ ] New asset files have their row in `ATTRIBUTION.md`; nothing taken from a proprietary product
- [ ] New dependency: pure Rust, permissive licence, reason given below

## Screenshots (UI changes)

<!-- Headless screenshots of our app only, never of the reference application. -->
````

<!-- file: .github/ISSUE_TEMPLATE/bug.md -->
````markdown
---
name: Bug or crash
about: Something broke, froze or lost work
labels: bug
---

**What happened** (and what you expected)

**Steps** (a synthetic file that reproduces it is the best report; never attach private documents)

**Version and platform** (`{{app}}-cli --version`, OS, GPU for display problems)

**Log** (the log file from the profile folder, if any)
````

<!-- file: .github/ISSUE_TEMPLATE/parity.md -->
````markdown
---
name: Works differently from the reference application
about: A feature is missing or behaves differently
labels: parity
---

**Feature** (its name in the reference application, menu path)

**What the reference application does** (observed: steps and result)

**What we do**

**How often you need it**
````
