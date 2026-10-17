# Phase 5 · Version 1.0, publication et maintenance

**But :** publier des versions fiables sur toutes les plateformes, puis maintenir et
approfondir sans régresser.
**Porte de sortie 1.0 :** la préparation « praticien courant » atteint l'objectif fixé par le
propriétaire ; aucun bogue de perte de données connu ; paquets signés pour chaque plateforme.

## Publier une version

Liste détaillée : [`../checklists/release.md`](../checklists/release.md). En résumé :

1. `cargo xtask ci` vert ; aucune issue de perte de données ouverte.
2. `cargo xtask version X.Y.Z` ; notes de version tirées du journal de `ROADMAP.md`.
3. Pousser sur la branche `release` : la CI construit, **signe** (secrets du propriétaire) et
   publie les paquets et `SHA256SUMS.txt`.
4. Vérifier l'installation et le lancement sur chaque plateforme (au moins : macOS, Windows
   x64, une distribution Linux, le web).
5. Mettre à jour le README (téléchargements, dépannage) et le stade.

Le **propriétaire** déclenche la publication ; un agent la prépare.

## Maintenir

- **Les plantages passent devant tout**, toujours.
- **Les rapports de parité** (« la référence fait X, vous faites Y ») suivent la
  [recette d'observation](recette-observation.md) puis la [recette de fonctionnalité](recette-fonctionnalite.md).
- **Remesure** régulière ; les chiffres ne montent que s'ils sont mérités.
- **Suivre la référence** : quand elle sort une nouvelle version, noter la version dans les
  docs (`Target:`), inventorier les nouvelles fonctions dans le catalogue (le pourcentage
  baisse : c'est honnête).
- **Dépendances** : mises à jour régulières, `cargo deny`/`cargo audit` ; un saut de version
  majeure d'une dépendance structurante (boîte à outils d'interface) est une tâche à part.
- **Contributeurs** : crédits dans l'application (fenêtre « À propos ») générés depuis
  l'historique ; chacun choisit lui-même comment il est nommé (WordCraft : `contributors.json`
  généré, `people.toml` écrit par chaque personne pour elle-même ; un agent ne remplit jamais
  l'entrée de quelqu'un d'autre).

## Aller au-delà de la référence

La promesse de la phase 0 (vitesse, formats ouverts, pilotage, plateformes) devient des lignes
« beyond » dans les docs de parité : macros enregistrables en JSON, MCP, CLI de conversion,
Linux et web, confidentialité. Un assistant IA intégré, s'il est voulu, est un client de plus
des mêmes commandes (et le choix du fournisseur est une décision du propriétaire).
