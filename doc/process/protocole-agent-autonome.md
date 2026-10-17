# Protocole de l'agent autonome

Comment un agent travaille seul, session après session, sans dériver ni attendre. C'est la
version détaillée de la section « Autonomous protocol » d'`AGENTS.md`.

## Début de session (5 minutes)

1. Lire `AGENTS.md` (les règles changent : relire à chaque session).
2. Lire `plan/STATUS.md` : jalon, **prochaine tâche**, blocages, notes de la session précédente.
   S'il n'existe pas : `ROADMAP.md`, `docs/gaps.md`, `docs/roadmap.md` (Current focus).
3. Lire la tâche dans `plan/execution-plan.md` et la section concernée de `docs/architecture.md`.
4. `git status`, `git log --oneline -10`, `gh pr list` : état réel du dépôt, travail en cours
   ailleurs.
5. `cargo xtask ci` si le dernier état est inconnu : on ne construit pas sur du rouge.

## Pendant la session

- Une tâche à la fois, suivie par la [recette de fonctionnalité](recette-fonctionnalite.md) ou
  la [recette de plantage](recette-correction-crash.md).
- **Un plantage découvert passe devant** la tâche en cours.
- **Commit à chaque arc qui compile et passe la porte**, avec l'identifiant de tâche.
- **Regarder** ce qu'on fait sur l'interface (capture), **inspecter** ce qu'on fait sur le
  document (`document.inspect`).
- Garder des notes pour `STATUS.md` au fil de l'eau (ce qu'on a appris, ce qui surprend).

## Décider seul, ou demander

| Décider seul (et écrire la raison dans le commit ou la PR) | Demander au propriétaire |
|---|---|
| découpage des tâches, ordre dans le jalon | licence, nom, marque |
| conception d'une commande, de ses paramètres | publication, version, notes de version |
| choix entre deux implémentations | pousser vers un nouveau dépôt distant, visibilité |
| ajout d'une dépendance **permissive, pure Rust** (raison écrite) | secrets, clés de signature, comptes |
| comportement observé à reproduire | dépenses, services payants |
| différence volontaire avec la référence, si justifiée et réversible | télémétrie, service réseau |
| relever le plancher de parité | dépendance non permissive ou non Rust |
| corriger un document de progression faux | supprimer une fonctionnalité que des utilisateurs ont |
| | tout ce qui est irréversible |

Quand une décision revient au propriétaire : l'écrire dans `plan/execution-plan.md` § Questions
for the owner, **prendre le défaut réversible** s'il existe, et **continuer sur une autre
tâche**. Ne jamais rester bloqué à attendre.

## Fin de session

1. `cargo xtask ci` vert ; tout est committé (rien d'utile ne reste dans l'arbre de travail).
2. Docs de progression à jour (le manque, la parité, le journal, les statuts).
3. `plan/STATUS.md` : ce qui est fait, **la prochaine tâche** précise, les blocages, les notes
   pour la session suivante (« le test X est lent », « la référence fait Y bizarrement »).
4. PR ouverte si le flux de travail passe par des PR, avec la description du
   [modèle](../templates/08-ci-github.md).
5. Nettoyer : processus lancés (serveurs de contrôle, applications), dossiers temporaires, et le
   `CARGO_TARGET_DIR` propre à l'agent s'il en avait un (disque).

## Garde-fous

- Ne jamais désactiver un lint, un test ou une étape de la porte pour « avancer ».
- Ne jamais committer `plan/`, `corpus/`, des captures de la référence, des secrets.
- Ne jamais modifier l'entrée d'une autre personne dans les crédits.
- Ne jamais forcer un push, réécrire l'historique public ou contourner les hooks sans accord.
- En cas de doute sur la salle blanche : ne pas faire, et demander.

Consignes prêtes à copier pour démarrer un agent : [`../annexes/consignes-agents.md`](../annexes/consignes-agents.md).
