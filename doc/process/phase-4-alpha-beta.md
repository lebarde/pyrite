# Phase 4 · De l'alpha à la bêta

**But :** passer de « les flux marchent » à « on peut s'y fier pour du travail réel » :
fidélité sur des fichiers réels, stabilité sur de vraies machines, comportement au plus près
de la référence.
**Porte de sortie :** tous les manques marqués **B** dans `docs/gaps.md` sont fermés.

## La liste B

En entrant en phase 4, re-classer `docs/gaps.md` et marquer **B** ce qui empêche un utilisateur
courant de travailler. La liste de WordCraft à ce stade donne le modèle :

| # | Manque bloquant typique | Travail |
|---|---|---|
| 1 | **Jamais testé sur des fichiers réels** | constituer un corpus réel (fichiers sous licence libre, ou synthétisés à partir de cas réels), ouvrir / rendre / aller-retour / comparer à la référence page par page |
| 2 | **Contenu perdu en silence** (objets non gérés) | préserver tout ce qui n'est pas compris, avec une image de repli |
| 3 | **Plantages et blocages sur le terrain** | traiter chaque rapport ; campagne de stabilité ; test d'endurance de la récupération |
| 4 | **Rendu / mise en page différent de la référence** | banc de comparaison (rendus page par page, SSIM, sauts de ligne), options de compatibilité, polices métriquement compatibles |
| 5 | **Fonctions de révision manquantes** dans les flux professionnels | (selon le domaine) |
| 6 | **Impression native** | dialogue d'impression système |
| 7 | **Profondeur des dialogues** | les dialogues que les utilisateurs avancés attendent |

## Les chantiers

### Corpus réel

- `corpus/` (ignoré par git) ; une sous-commande `cargo xtask corpus [--download]` à ajouter pour les corpus libres ([idées d'ajouts](../doc/09-outillage-xtask-ci.md#idées-dajouts-selon-le-projet)).
- Les tests qui s'en servent **se sautent** quand il est absent (la CI publique n'a pas les
  fichiers non redistribuables).
- Pour chaque fichier : ouvrir sans erreur, rendre sans panique, enregistrer, rouvrir, comparer
  (structure, puis rendu). Les échecs deviennent des issues, puis des tests synthétiques
  minimaux (committables).

### Comparaison de rendu

Une sous-commande `cargo xtask visual-diff ref.pdf test.pdf out/` (à ajouter, comme dans WordCraft) : les deux rendus page par page, score de
similarité, sauts de ligne différents, décalages. Les PDF de la référence restent locaux.

### Campagne de stabilité

- Toutes les issues de plantage, blocage et échec d'écriture ouvertes, une par une
  ([recette-correction-crash.md](recette-correction-crash.md)).
- Test d'endurance : session longue scriptée par le canal de contrôle (milliers de commandes
  aléatoires valides), récupération active, mémoire surveillée.
- Démarrage sur matériel varié (pilotes graphiques !) : options de repli documentées.

### Retours d'utilisateurs

Le journal des issues est une preuve : WordCraft compte dans son évaluation « 120 issues
d'utilisateurs extérieurs, 4 éloges, 0 "j'ai quitté la référence" ». Ces chiffres entrent dans
les abattements de préparation.

## Porte de sortie

- [ ] Tous les manques **B** fermés (ou explicitement déclassés par le propriétaire, avec raison).
- [ ] Corpus réel ouvert sans plantage ; aller-retour sans perte silencieuse.
- [ ] Aucun plantage ni blocage connu non résolu sur les plateformes principales.
- [ ] Remesure complète ; stade **bêta** dans `ROADMAP.md` avec justification.
