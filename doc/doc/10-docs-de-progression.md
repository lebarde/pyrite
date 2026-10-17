# 10 · Les documents de progression

> L'état du projet est lisible à tout moment, par un humain qui découvre le dépôt comme par un
> agent qui commence sa session : stade, chiffres (mesurés ou estimés, et comment), manques
> classés avec leur coût, jalons, journal. Les documents se mettent à jour **dans le commit**
> qui change le code.

## Le jeu de documents

Templates : [`templates/07-docs-projet.md`](../templates/07-docs-projet.md).

```text
README.md                    la vitrine : pourquoi, ce qui marche, démarrage rapide
AGENTS.md (+ CLAUDE.md)      le contrat de travail des agents
ROADMAP.md                   le RÉSUMÉ : stade, chiffres clés, par dimension, à venir, JOURNAL
docs/
  target-app-parity.md       l'ÉVALUATION : méthode, domaines pondérés, chiffres de préparation, abattements
  gaps.md                    la LISTE DE TRAVAIL : un manque par ligne, classé
  roadmap.md                 les JALONS, la porte alpha, le « Current focus »
  architecture.md            les couches telles qu'elles sont, flux de données, tests
  behavior-parity.md         comportement observé ↔ test (une ligne = un test)
  file-format-parity.md      formats : lecture / écriture / aller-retour / spécification
  ui-parity.md               interface : éléments, raccourcis, dialogues
  (layout-, hardware-, localization-parity.md selon le domaine)
  control-protocol.md, mcp.md  les interfaces pour les agents
  parity-checklist.md        GÉNÉRÉ par cargo xtask parity
ATTRIBUTION.md               une ligne par actif
plan/                        LOCAL (ignoré par git) : STATUS.md, execution-plan.md, architecture.md, observations/
```

Chaque document a **un rôle** et renvoie aux autres au lieu de les répéter : le résumé
(`ROADMAP.md`) cite l'évaluation, qui cite la liste de travail, qui cite la doc de parité
détaillée.

## La ligne de statut

En tête de chaque document de progression (vérifié par `cargo xtask docs`) :

```markdown
> **Last reviewed:** 2026-10-10 · **Last updated:** 2026-10-14 · **Change:** minor (Czech proofing; previously major: full re-measure) · **Target:** Reference App 16.113
```

- **Last reviewed** : la dernière relecture complète (tout le document vérifié contre le code).
- **Last updated** : la dernière modification.
- **Change** : `trivial` (une ligne, un fait), `minor` (une section, un chiffre), `major`
  (restructuration, remesure) + un résumé, éventuellement « previously … ».
- **Target** : la version exacte du logiciel de référence mesurée.

Et en pied, l'historique :

```markdown
## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-10-14 | trivial | Gap 19: ODT tracked insertions and deletions read and written |
```

Conseil : gardez la ligne « Change » courte (WordCraft l'a laissée grossir en une liste de
dizaines de « previously trivial », ce qui la rend illisible) ; l'historique est fait pour ça.

## `ROADMAP.md` : le résumé

1. **Le stade** en première ligne, et la distance au stade suivant (points et heures).
2. **Les chiffres clés**, chacun marqué *mesuré* (avec l'outil) ou *estimé* (avec la méthode).
3. **Par dimension** : fonctions, interface, formats, mise en page, stabilité, performance,
   plateformes, localisation, écosystème, IA… chacune avec parité, heures, doc de référence.
4. **À venir** : les 5 à 7 prochaines choses, classées.
5. **Le journal** (*progress log*) : une ligne datée par livraison visible, écrite pour un
   utilisateur (« Copied text keeps its formatting in other programs (#1523) »), avec les limites
   (« RTF on the clipboard is not written yet »).

## `docs/gaps.md` : la liste de travail

| # | Manque | B | Preuves | Impact | Heures | Doc |
|---|---|---|---|---|---|---|
| 1 | **Jamais testé sur des fichiers réels** | B | aucun corpus dans le dépôt ; tests synthétiques | tout le monde : les fichiers reçus sont ceux qui cassent | 30–50 | file-format-parity.md |

- **Classé** par ce qui empêche le plus un utilisateur de la référence de changer.
- **B** = bloque le stade suivant (la liste « B » est la définition de la bêta).
- **Preuves** : issues, code, tests, observations ; pas d'impression.
- **Honnête sur le partiel** : « drawing-level ink preserved; ink nested in groups remains
  unsupported ».
- Les agents **prennent par le haut**, vérifient les PR ouvertes, et **mettent la ligne à jour**
  (ou la suppriment) dans le commit qui ferme le manque.
- Une section « By kind » regroupe les mêmes manques par domaine pour les agents spécialisés.

## Les docs de parité détaillées

Une par dimension qui le mérite, chacune une **grille** : élément de la référence, état chez
nous (✅ 🟡 ❌), preuve (test, code), notes. La doc de comportement est spéciale : **chaque ligne
nomme son test**.

## Les chiffres : mesuré ou estimé

| Mesuré (un outil le recalcule) | Estimé (une méthode écrite) |
|---|---|
| couverture du catalogue (`cargo xtask parity`) | profondeur par domaine |
| nombre de commandes, de tests, de lignes (`cargo xtask stats`) | préparation par public |
| temps de mise en page (banc d'essai) | heures restantes |
| issues ouvertes (`gh issue list`) | abattements |

Ne jamais présenter une estimation comme une mesure. Une estimation corrigée garde la trace de
l'erreur (WordCraft : « the earlier "≈120–150 h to 100%" left out localization, … »).

## `plan/` : les notes locales

Ignoré par git, propre à la machine du propriétaire et de ses agents :

- `STATUS.md` : jalon courant, **prochaine tâche**, blocages, notes pour la session suivante.
- `execution-plan.md` : les tâches détaillées (`M2.3`), critères d'acceptation, estimations ;
  le protocole autonome (§5) ; les questions pour le propriétaire.
- `architecture.md` : les notes de conception longues (la version committée est `docs/architecture.md`).
- `observations/` : captures et notes d'observation de la référence (jamais committées).

Si `plan/` manque (nouveau contributeur, autre machine), on repart de `ROADMAP.md`,
`docs/gaps.md` et `docs/roadmap.md` (Current focus) : les docs committées suffisent à
reprendre.

## Quand mettre à jour quoi

| Événement | Documents |
|---|---|
| Une fonctionnalité livrée | `gaps.md` (ligne fermée ou réduite), la doc de parité du domaine, le journal de `ROADMAP.md`, `parity-checklist.md` régénéré, statut + historique de chaque doc touché |
| Un comportement observé | `behavior-parity.md` + le test |
| Un plantage corrigé | journal ; `gaps.md` si c'était un manque de stabilité listé |
| Une remesure complète (régulière, par exemple à chaque jalon) | `target-app-parity.md` (major), `ROADMAP.md` chiffres, `gaps.md` re-classé, `roadmap.md` Current focus |
| Une nouvelle crate | `architecture.md`, `AGENTS.md` (table des couches) |
| Une décision du propriétaire | `plan/execution-plan.md` (questions), puis le doc concerné |
