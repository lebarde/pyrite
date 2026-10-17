# Phase 1 · Squelette

**But :** un dépôt dont toutes les garanties fonctionnent avant la première vraie
fonctionnalité : couches, commandes, transactions, tests de structure, pilotage, docs, CI.
**Durée typique :** 1 à 3 jours.
**Porte de sortie :** `cargo xtask ci` vert **en CI sur les trois OS** ; catalogue complet ;
`AGENTS.md` adapté au projet ; `plan/STATUS.md` pointe la première tâche de la phase 2.

## Étapes

### M0.1 · Générer le projet

[`../templates/README.md`](../templates/README.md) : compiler `scaffold`, générer, `cargo fmt`,
`cargo xtask parity`, `cargo xtask ci`, premier commit. 15 minutes.

### M0.2 · Adapter `AGENTS.md`

C'est le contrat de travail. Relire chaque section et l'adapter :

- la phrase de présentation (cible, promesse) ;
- la table des couches (les crates prévues : `layout`, `render`, `pdf`…, même vides) ;
- les règles du domaine (« la frappe se comporte comme la référence » devient « le pinceau se
  comporte comme la référence », etc.) ;
- les commandes pour lancer et regarder l'application ;
- les décisions du propriétaire.

Garder `CLAUDE.md` comme simple renvoi (ou lien symbolique) vers `AGENTS.md`.

### M0.3 · Remplir le catalogue

Transformer l'inventaire de la phase 0 en lignes `Zone|Groupe|Fonction|domaine.id` dans
`crates/engine/src/catalog.rs` :

- **toutes** les fonctions, y compris celles qui ne viendront que dans un an ;
- identifiants choisis maintenant, cohérents (`table.insertRowAbove`, pas `insert_row_above`
  ici et `addRow` là) ;
- les commandes de démonstration du squelette qui ne correspondent à rien chez vous sont
  supprimées (ou renommées vers l'identifiant du catalogue).

Puis `cargo xtask parity` : le pourcentage chute (c'est normal) ; fixer `PARITY_FLOOR` juste
en dessous du chiffre réel.

### M0.4 · Remplir les docs de progression

`ROADMAP.md` (stade pré-alpha, chiffres de départ), `docs/target-app-parity.md` (méthode,
domaines pondérés à 0 %), `docs/gaps.md` (les grands manques), `docs/roadmap.md` (jalons et
porte alpha à partir des flux essentiels), les docs de parité par dimension retenue. `cargo
xtask docs` vérifie la forme.

### M0.5 · Découper les jalons

Dans `plan/execution-plan.md`, un jalon par zone fonctionnelle de la référence (souvent un
onglet ou un menu : M2 « Accueil », M3 « Insertion »…), plus des jalons transverses (formats,
performance, localisation, publication). Chaque jalon : une liste de tâches `Mx.n`, chacune
assez petite pour être livrée et committée en une session, avec son critère d'acceptation.

### M0.6 · Brancher la CI

Pousser le dépôt (décision du propriétaire pour la visibilité), vérifier que le workflow passe
sur les trois OS. Activer la protection de branche (la CI doit passer avant fusion).

## Ce qu'on ne fait pas encore

- Pas d'interface élaborée : la CLI et MCP suffisent pour vérifier le moteur.
- Pas d'optimisation.
- Pas de format externe complexe (il vient en phase 2 ou 3, après le modèle).

## Porte de sortie (à cocher)

- [ ] `cargo xtask ci` vert localement et en CI (macOS, Windows, Linux).
- [ ] Catalogue complet ; `PARITY_FLOOR` fixé ; `docs/parity-checklist.md` committé.
- [ ] `AGENTS.md` adapté ; `CLAUDE.md` renvoie vers lui.
- [ ] Docs de progression remplies (stade, méthode, manques, jalons, porte alpha).
- [ ] `plan/STATUS.md` : prochaine tâche = première tâche de la phase 2.
