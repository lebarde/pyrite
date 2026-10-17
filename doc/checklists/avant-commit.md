# Avant chaque commit

- [ ] `cargo xtask ci` vert (sans `--skip` sauf poste sans cible wasm, et jamais en CI)
- [ ] Message : `<id de tâche>: <ce qui change pour l'utilisateur>` (`M2.4: italic (Mod+I)`, `fix #1440: …`)
- [ ] Code, tests, docs, catalogue régénéré, attributions : **dans le même commit**
- [ ] Rien de `plan/`, `corpus/`, captures de la référence, fichiers produits par elle, secrets
- [ ] `git status` propre après le commit (rien d'utile oublié)
