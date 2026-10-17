# Démarrage d'un projet

Phases 0 et 1 : [process/phase-0-cadrage.md](../process/phase-0-cadrage.md),
[process/phase-1-squelette.md](../process/phase-1-squelette.md).

- [ ] Fiche de cadrage remplie : référence et version exacte, promesse, publics et flux essentiels, dimensions, formats, plateformes, techniques
- [ ] Décisions du propriétaire listées avec leurs défauts provisoires (licence, nom, dépôt, signature, télémétrie)
- [ ] Inventaire complet de la référence (menus, barres, menus contextuels, dialogues, formats) — noms seulement
- [ ] Projet généré avec `scaffold` ; `cargo fmt --all` ; `cargo xtask parity` ; `cargo xtask ci` vert
- [ ] `AGENTS.md` adapté (présentation, couches prévues, règles du domaine, commandes de lancement, décisions)
- [ ] `catalog.rs` rempli avec **toutes** les fonctions ; `PARITY_FLOOR` fixé sous le chiffre réel
- [ ] Docs de progression remplies (stade pré-alpha, méthode, manques, jalons, porte alpha)
- [ ] `plan/STATUS.md` et `plan/execution-plan.md` : jalons découpés en tâches `Mx.n`
- [ ] Dépôt poussé (visibilité décidée par le propriétaire) ; CI verte sur macOS, Windows, Linux
- [ ] Protection de branche : CI obligatoire avant fusion
