# Manifeste Forge

Les règles **non négociables**. Tout le reste de la méthode se discute et s'adapte ; ces règles,
non. Elles sont recopiées dans le `AGENTS.md` de chaque projet
([template](templates/07-docs-projet.md)) et, quand c'est possible, **vérifiées par un outil**
plutôt que par la bonne volonté.

| # | Règle | Vérifiée par |
|---|---|---|
| 1 | **Le travail de l'utilisateur ne se perd jamais.** Pas de panique en production, sauvegarde atomique, filet de sécurité qui restaure le document. Un plantage se corrige avant toute nouvelle fonctionnalité. | `#![deny(clippy::unwrap_used, …)]`, `hostile_params_never_panic`, `a_panicking_command_is_contained` |
| 2 | **Toute entrée externe est hostile.** Fichiers, paramètres de commande, requêtes d'agents : types vérifiés, nombres bornés, positions validées, allocations plafonnées, récursion limitée. | `clippy::indexing_slicing`, tests de propriétés, test des paramètres absurdes |
| 3 | **Tout est une commande.** Aucune action utilisateur n'existe hors du registre. L'interface n'a pas de logique métier. | revue ; tests de structure du registre |
| 4 | **Une commande qui échoue ne change rien.** Ni le document, ni la sélection, ni l'historique. | `a_failed_command_changes_nothing` |
| 5 | **Les couches ne remontent jamais.** Rien sous l'interface ne dépend d'une boîte à outils graphique. Seul le module d'E/S touche au disque. | `cargo xtask layers`, `command_modules_never_touch_the_file_system` |
| 6 | **Salle blanche.** On observe la référence de l'extérieur ; on ne lit pas son installation, on ne copie ni son code, ni ses textes, ni ses actifs. Pas de code GPL/LGPL/AGPL. | revue ; `.gitignore` de `plan/observations/` |
| 7 | **Aucun actif sans attribution.** Chaque image, icône, police, son a sa ligne : auteur, source, licence. On préfère dessiner en code. | `cargo xtask assets` |
| 8 | **Les chiffres sont honnêtes.** Ce qui est mesuré l'est par un outil ; ce qui est estimé le dit et dit comment. Le plancher de parité ne descend jamais. | `cargo xtask parity --check`, `parity_floor` |
| 9 | **Une seule porte, toujours verte.** `cargo xtask ci` avant chaque commit ; la CI lance la même commande sans rien sauter. | CI GitHub |
| 10 | **Le comportement se fige par un test.** Une ligne de doc de parité sans test est un souhait. Un correctif sans test de régression n'est pas fini. | revue ; `tests_behavior.rs` |
| 11 | **Les docs suivent le code.** Une fonctionnalité livrée met à jour le manque, la doc de parité, le journal, les lignes de statut. | `cargo xtask docs` |
| 12 | **Le propriétaire décide de l'irréversible.** Licence, publication, dépôts distants, secrets, argent, télémétrie, suppression d'une fonctionnalité. Tout le reste, l'agent décide et l'écrit. | `AGENTS.md` § Decisions |

## Ce que la méthode refuse

- **« Je mets un `unwrap()` pour l'instant. »** Il n'y a pas d'« instant » : le code temporaire
  est celui qui reste. Une fonctionnalité inachevée renvoie une erreur ou est désactivée.
- **« Le bouton appelle directement la fonction. »** Alors ni le raccourci, ni la macro, ni
  l'agent, ni le test ne peuvent la déclencher de la même façon.
- **« C'est à 90 %. »** Selon quel outil ? Sinon, c'est une estimation, et elle dit sa méthode.
- **« Je reprends juste leur icône, je la referai plus tard. »** Non. Jamais. Pas même
  temporairement.
- **« La CI est rouge mais c'est un test instable. »** Un test instable est un bogue : on le
  corrige ou on le supprime avec une raison écrite, on ne le contourne pas.
- **« On documentera à la fin. »** La fin n'arrive pas ; la doc se met à jour dans le commit.

## Ce que la méthode promet

- À l'**utilisateur** : un logiciel qui ne perd pas son travail et se comporte comme il s'y
  attend.
- Au **propriétaire** : un état du projet lisible à tout moment (stade, chiffres, manques classés
  avec leur coût), et des décisions qui ne lui échappent pas.
- Aux **agents** : des règles écrites, des outils qui disent oui ou non sans ambiguïté, et un
  squelette où chaque nouvelle commande hérite gratuitement des garanties des autres.
