# Phase 2 · Noyau et tranche verticale

**But :** le vrai modèle du domaine et une **tranche verticale** complète : créer, éditer,
annuler, enregistrer, rouvrir — dans une fenêtre, en CLI et par MCP. Toutes les couches existent
et sont traversées au moins une fois.
**Durée typique :** 1 à 4 semaines selon le domaine.
**Porte de sortie :** un utilisateur peut faire le flux le plus simple de bout en bout dans la
fenêtre ; un agent peut faire le même par MCP et le vérifier par `document.inspect`.

## Étapes

### M1.1 · Le modèle du domaine (L1)

Remplacer `crates/model` par le modèle réel ([doc/04](../doc/04-session-undo-transactions.md#concevoir-le-modèle-de-son-domaine)) :

1. l'unité d'édition partagée par `Arc` ;
2. les positions et leur validation (`check`, `clamp`) ;
3. les primitives d'édition en `Result` ;
4. les invariants (`validate`, `ensure_*`) ;
5. la sérialisation complète (format natif) ;
6. les tests de propriétés (« n'importe quelle suite d'éditions… »).

Les commandes de démonstration sont adaptées au nouveau modèle au fil de l'eau ; les tests de
structure restent verts à chaque étape.

### M1.2 · Les commandes de base (L4)

Saisie, suppression, sélection, déplacements, annulation, presse-papiers, enregistrement :
le vocabulaire minimal. Chacune suit la [recette](recette-fonctionnalite.md), avec ses
observations dans `docs/behavior-parity.md` et ses tests de comportement.

### M1.3 · Les couches de calcul et de rendu (L2–L3)

Le moteur de mise en page (ou de calcul, de composition…) **incrémental dès le départ** (cache
par révision de bloc) et un rendu (rastériseur) qui produit des pages/images depuis une liste
d'affichage. Un export (PDF, image) qui parcourt la même liste d'affichage. Budgets de
performance écrits ([doc/13](../doc/13-performance.md)).

### M1.4 · L'interface mince (L6) et l'application de bureau

`scaffold --with-optional` fournit `crates/ui` et `apps/<app>` (ou les écrire à partir du
template). Puis : le canevas du document dessiné par le rendu, la barre d'outils et les
raccourcis par identifiants, la palette, la barre d'état. Le harnais de captures sans écran
(`ui_shot`) dès maintenant : chaque travail d'interface sera regardé.

### M1.5 · Le premier format externe

Le format le plus important de la référence, en lecture d'abord, d'après la spécification
publique ; puis l'écriture ; tests d'aller-retour et fichiers hostiles ; ce qu'on ne comprend
pas encore est **préservé** opaque.

### M1.6 · Le web

`apps/<app>-web` (lanceur web d'eframe) ; `cargo xtask wasm` vert ; un test manuel dans un
navigateur.

### M1.7 · Calibrer les estimations

Avec les premières semaines d'historique : lignes et heures par type de tâche → recalibrer les
heures de `docs/target-app-parity.md`.

## Porte de sortie

- [ ] Créer, éditer, annuler, enregistrer, rouvrir : dans la fenêtre, en CLI, par MCP.
- [ ] Chaque couche existe et est traversée ; `cargo xtask layers` vert.
- [ ] Captures sans écran disponibles ; l'interface a été regardée.
- [ ] Premier format externe lu (et écrit si possible) avec tests d'aller-retour et hostiles.
- [ ] Build web vert.
- [ ] Estimations recalibrées ; `ROADMAP.md` à jour.
