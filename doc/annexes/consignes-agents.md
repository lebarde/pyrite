# Consignes prêtes à l'emploi pour les agents

Des messages à copier tels quels (en adaptant les `<…>`) pour lancer un agent sur chaque type
de travail. Ils supposent un projet généré avec la méthode (donc un `AGENTS.md`, un
`plan/STATUS.md` et des docs de progression). Ils sont en français ; l'agent travaille dans la
langue des fichiers du projet.

---

## 1. Amorcer un nouveau projet

```text
Tu démarres un nouveau projet Rust selon la Méthode Forge, dont le dossier est <chemin/methode>.
Lis d'abord <chemin/methode>/README.md, MANIFESTE.md, process/00-cycle-de-vie.md,
process/phase-0-cadrage.md et process/phase-1-squelette.md.

Le projet : <description en deux phrases>. Référence : <logiciel> <version exacte>.
Nom : --app <nom> --name <Nom> --target "<référence>".

1. Rédige la fiche de cadrage (phase 0) dans plan/cadrage.md ; liste les décisions qui me
   reviennent avec un défaut réversible pour chacune. Montre-moi la fiche avant d'aller plus loin.
2. Après mon accord : génère le projet (templates/README.md), fais passer cargo xtask ci,
   adapte AGENTS.md, remplis le catalogue à partir de l'inventaire, remplis les docs de
   progression, découpe les jalons dans plan/execution-plan.md, et fais le premier commit.
Ne pousse rien vers un dépôt distant sans me demander.
```

## 2. Session de travail autonome (la plus courante)

```text
Lis AGENTS.md et suis son protocole autonome. Commence par plan/STATUS.md (ou, s'il manque,
ROADMAP.md, docs/gaps.md et docs/roadmap.md). Vérifie les PR ouvertes avant de choisir.
Travaille tâche après tâche avec la recette de fonctionnalité ; un plantage découvert passe
devant. cargo xtask ci avant chaque commit ; un commit par arc, avec l'identifiant de tâche.
Mets à jour les docs de progression dans le même commit. Décide seul de tout ce qui n'est pas
listé dans « Decisions that belong to the owner » ; pour le reste, écris la question dans
plan/execution-plan.md, prends le défaut réversible et continue. Termine par la liste
« fin de session » et un plan/STATUS.md précis.
```

## 3. Implémenter une fonctionnalité précise

```text
Implémente <fonction> (catalogue : <Zone|Groupe|Fonction|id>) en suivant la recette de
fonctionnalité d'AGENTS.md :
- observe d'abord le comportement de <référence> en boîte noire (documents synthétiques,
  captures de sa fenêtre seulement, rangées dans plan/observations/) et écris-le dans
  docs/behavior-parity.md avec le nom des tests ;
- écris les tests avant la commande ; la commande passe par Session::run ; branche-la dans
  l'interface et regarde le résultat en capture sans écran ;
- mets à jour gaps.md, la doc de parité, le journal de ROADMAP.md, régénère la parité, relève
  le plancher si possible ; cargo xtask ci ; commit « <id tâche>: … ».
```

## 4. Corriger un plantage

```text
Issue #<n> : <résumé>. Suis la recette de correction de plantage : reproduis d'abord par un test
qui échoue (fichier hostile synthétisé dans le test, jamais le fichier de l'utilisateur),
corrige la cause, cherche et corrige les autres occurrences du même motif, ajoute la charge
utile à hostile_params_never_panic si elle est générique. Rien d'autre dans cette PR.
Journal de ROADMAP.md et gaps.md à jour ; commit « fix #<n>: … ».
```

## 5. Remesurer la parité

```text
Fais une remesure complète de la parité selon checklists/remesure-parite.md : version exacte de
<référence>, inventaire des fonctions nouvelles dans le catalogue, cargo xtask parity et stats,
profondeur par domaine avec preuves (tests, issues, code), trois chiffres de préparation avec
abattements justifiés, heures recalibrées sur l'historique des PR (git log, lignes et durées),
gaps.md re-classé (B revu), roadmap.md Current focus, ROADMAP.md. Distingue toujours mesuré et
estimé. Change « major » daté sur chaque doc. Ne modifie pas le code.
```

## 6. Campagne de stabilité

```text
Campagne de stabilité : liste toutes les issues ouvertes de plantage, blocage, perte de données
ou échec d'écriture (gh issue list), classe-les par gravité, et traite-les une par une avec la
recette de plantage (une PR par issue). Ensuite, écris un test d'endurance : une session pilotée
par le canal de contrôle qui joue des milliers de commandes valides aléatoires (graine fixée,
imprimée) et vérifie après chacune document.inspect et l'absence d'erreur interne.
```

## 7. Travail d'interface

```text
Tâche d'interface : <élément>. L'interface reste mince : toute action est un Session::run.
Couleurs par jetons de thème uniquement, icônes dessinées en code, libellés d'accessibilité sur
les contrôles personnalisés. Prends des captures sans écran avant et après, lis-les, compare
avec <référence> côte à côte (captures de la référence en local seulement). Aucun actif de la
référence, même temporairement. Ne pilote pas de fenêtre au clavier sur la machine.
```

## 8. Agent spécialisé en parallèle

```text
Tu travailles en parallèle d'autres agents. Tu possèdes uniquement les crates <a> et <b> (et
les docs de leur domaine) pour cette tâche : <tâche>. Utilise CARGO_TARGET_DIR=/tmp/target-<toi>
et {{APP}}_PROFILE_DIR=/tmp/profile-<toi>, un port de contrôle à toi (<port>). Une branche et
une PR petite et indépendante. Vérifie gh pr list avant de commencer. Supprime ton dossier de
build à la fin.
```

## 9. Revue d'une PR par un agent intégrateur

```text
Relis la PR #<n> avec checklists/revue-pr.md. Vérifie en particulier la salle blanche (aucun
actif ni texte propriétaire), que le comportement est dans une commande, les preuves (tests,
docs de parité), l'honnêteté des chiffres. Rebase si nécessaire et résous les conflits de docs.
Écris ton avis dans la PR. Ne fusionne pas : la fusion revient au propriétaire.
```

## 10. Utiliser le logiciel lui-même comme agent (MCP)

```text
Tu pilotes <App> par MCP (outils list_commands, execute, batch, inspect_document…). Commence par
list_commands. Chaque commande a un exemple de paramètres qui fonctionne. Après chaque
modification, vérifie avec inspect_document. Une commande qui échoue ne change rien : lis le
message, corrige les paramètres, recommence. Tu ne peux lire que sous <racine lecture> et écrire
que sous <racine écriture>. Tes modifications sont signées « <Nom (rôle)> ».
```
