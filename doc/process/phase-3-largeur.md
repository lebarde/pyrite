# Phase 3 · Largeur fonctionnelle

**But :** couvrir la référence, jalon après jalon, en gardant la profondeur honnête et les
portes vertes. C'est la phase la plus longue (WordCraft : plusieurs centaines d'heures d'agent,
fortement parallélisées).
**Porte de sortie :** les jalons fonctionnels prévus pour l'alpha sont faits et **la porte
alpha passe** (chaque flux essentiel complet de bout en bout, enregistrement et réouverture
compris, sur la plateforme principale).

## Le rythme

```text
pour chaque jalon (une zone de la référence : un onglet, un menu, un domaine) :
    1. observer la zone entière dans la référence (recette-observation)
    2. découper en tâches Mx.n dans plan/execution-plan.md (une session chacune)
    3. pour chaque tâche : recette-fonctionnalite (test → commande → interface → docs → ci → commit)
    4. fin de jalon : remesure de la zone (profondeur), journal, plancher de parité relevé
    5. les plantages trouvés en route passent DEVANT (recette-correction-crash)
```

## Ordre des jalons

1. **Ce qui sert à tous les flux essentiels** d'abord (saisie, sélection, presse-papiers,
   mise en forme de base, enregistrement).
2. **Le format de la référence** au plus tôt et en continu : les fichiers reçus sont ceux qui
   cassent ; ouvrir ce qu'on reçoit vaut plus qu'une fonction avancée.
3. **Les zones par poids d'usage** (colonne « Poids » de l'évaluation).
4. Les dimensions transverses en parallèle quand c'est possible : performance, accessibilité,
   localisation, plateformes.

## Garder la profondeur honnête

- Une commande « présente » mais partielle est marquée partielle dans la doc de parité du
  domaine, avec ce qui manque ; sa ligne de manque reste dans `gaps.md`.
- **Préserver avant d'éditer** : un objet du format de la référence qu'on ne sait pas encore
  éditer (graphique, objet incorporé) est au moins conservé tel quel à l'enregistrement, et si
  possible affiché (image de repli). Le perdre en silence est un manque bloquant.
- **Dialogues** : la référence a des dizaines de dialogues ; chaque dialogue est une interface
  sur une commande (ou plusieurs), jamais l'inverse.

## Paralléliser

Quand les fondations sont stables, plusieurs agents travaillent en même temps sur des crates
différentes ([travail-parallele.md](travail-parallele.md)) : un sur un format, un sur la mise
en page, un sur l'interface, un sur une langue. Le propriétaire devient le goulot (revue des
PR) : WordCraft a eu jusqu'à ~45 PR ouvertes ; la tâche n° 1 de sa feuille de route était
« revoir et fusionner les PR qui ferment déjà des manques ». Limiter le nombre de PR ouvertes
par agent, et préférer des PR petites et indépendantes.

## Remesurer

À chaque jalon (ou toutes les 2 à 4 semaines) : remesure complète de
`docs/target-app-parity.md` (profondeur par domaine, dimensions, préparation par public,
abattements avec preuves), `gaps.md` re-classé, `roadmap.md` « Current focus » mis à jour.
C'est un changement **major** des docs, daté.

## La porte alpha

Dans `docs/roadmap.md` :

| Flux essentiel | De bout en bout ? | Preuves | Heures pour passer |
|---|---|---|---|
| Créer, mettre en forme, enregistrer et rouvrir | oui | tests de comportement, aller-retour | 0 |
| Ouvrir un fichier reçu, le modifier, le renvoyer | partiel (non bloquant) | ouvert par la référence ; pas de corpus réel | 0 (travail bêta : …) |

« Partiel » signifie imparfait mais **complet** ; un flux qui ne se termine pas bloque l'alpha.
Quand toutes les lignes passent, le stade de `ROADMAP.md` devient **alpha**, avec la
justification (« pourquoi alpha », « pourquoi pas bêta »).
