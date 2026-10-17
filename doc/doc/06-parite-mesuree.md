# 06 · La parité se mesure

> Le catalogue liste **toutes** les fonctions du logiciel de référence, chacune associée à un
> identifiant de commande. Un outil compare le catalogue au registre et calcule le pourcentage.
> Un test garantit que ce pourcentage ne descend jamais sous un plancher qui ne fait que monter.

## Pourquoi mesurer

Sans mesure, l'avancement d'un grand projet se raconte (« c'est presque fini ») ; avec des
agents qui produisent vite, le récit dérive encore plus vite que le code. La mesure rend trois
services :

1. **Elle dit la vérité** au propriétaire et aux utilisateurs.
2. **Elle produit la liste de travail** : ce qui manque est écrit, avec l'identifiant attendu.
3. **Elle empêche les régressions** : supprimer ou renommer une commande fait baisser le
   chiffre et casse le test du plancher.

## Trois niveaux de mesure

| Niveau | Question | Nature | Outil |
|---|---|---|---|
| **Couverture du catalogue** | Chaque fonction de la référence a-t-elle une commande ? | **mesuré** | `cargo xtask parity` → `docs/parity-checklist.md` |
| **Profondeur** | Chaque fonction fait-elle tout ce que fait la référence, aussi bien ? | estimé, pondéré | `docs/target-app-parity.md` (tables par domaine) |
| **Préparation** | Un utilisateur réel peut-il remplacer la référence par notre logiciel ? | estimé, avec abattements | `docs/target-app-parity.md` § Readiness |

La couverture peut atteindre 97 % quand la préparation est à 60 % (c'est l'état de WordCraft) :
**présence n'est pas profondeur**. Les deux chiffres sont publiés côte à côte, avec leur nature.

## Niveau 1 : le catalogue

Code : [`templates/04-crate-engine.md`](../templates/04-crate-engine.md) (`catalog.rs`).

```rust
pub const PARITY_FLOOR: f64 = 60.0;   // ne fait que monter

/// `Area|Group|Feature|command id`
pub const CATALOG: &str = "\
File|File|Save As|file.saveAs
Edit|Clipboard|Paste|edit.paste
Home|Font|Bold|format.bold
…";
```

Règles :

- **Exhaustif dès le début.** La passe d'observation de la phase 1 liste *tous* les menus,
  rubans, barres d'outils, menus contextuels et dialogues principaux. Un catalogue qu'on ne
  remplit qu'au fur et à mesure qu'on implémente mesure… ce qu'on a implémenté.
- **Noms de fonctions seulement**, en mots à nous si le libellé est long.
- **Une ligne par fonction**, identifiant choisi d'avance (`domaine.nomEnCamel`) : quand la
  commande arrivera, elle prendra cet identifiant.
- **Ajouter une fonction découverte** fait baisser le pourcentage : c'est voulu, le chiffre
  reste honnête. Le plancher se règle sous le chiffre réel, jamais en retirant des lignes.
- **Monter le plancher** à chaque fois qu'on ferme un lot de manques (`parity_floor` le teste).
- `cargo xtask parity --check` (dans `ci`) échoue si `docs/parity-checklist.md` n'est pas à
  jour : les chiffres des docs ne peuvent pas dériver du code.

## Niveau 2 : la profondeur, par domaine

Dans `docs/target-app-parity.md`, une table :

| Domaine | Poids | Parité | Heures | Preuves et manques |
|---|---|---|---|---|
| Saisie, sélection, annulation, recherche | 12 | 85 % | 8–12 | tests de comportement ; manque : volet presse-papiers |
| Mise en forme | 11 | 82 % | 8–12 | … |

- **Poids** : part estimée du temps d'un utilisateur typique dans le domaine ; la colonne fait
  100.
- **Parité** : profondeur et fidélité, pas présence.
- **Preuves** : chaque chiffre cite d'où il vient (tests, issues, observations, code).
- **Profondeur pondérée** = Σ poids × parité / 100.

## Niveau 3 : la préparation, par public

WordCraft calcule trois chiffres, chacun avec ses heures restantes :

| Public | Méthode |
|---|---|
| **Cible complète** (prêt pour le travail réel) | somme pondérée sur les **dimensions** : fonctions, interface, formats, mise en page, stabilité, performance, plateformes, localisation, matériel, écosystème, IA… |
| **Praticien courant** | profondeur des domaines de son travail hebdomadaire × **abattements** écrits (fidélité d'interaction ×0,93, stabilité ×0,90, échange de fichiers ×0,90) |
| **Utilisateur essentiel** | profondeur des fonctions de base × abattements (lancement ×0,90, découvrabilité ×0,95, ouverture des fichiers reçus ×0,92) |

Chaque abattement a sa ligne de preuves (issues ouvertes, absence de corpus de test réel, etc.).
Ces chiffres sont des **estimations** et le disent ; leur intérêt est d'être recalculés de la
même façon à chaque remesure, donc comparables dans le temps.

## Les heures

Les estimations sont en **heures d'agent** (temps réel d'un agent qui travaille), **calibrées
sur l'historique du dépôt** : WordCraft a mesuré par exemple ~9 700 lignes en ~5 h pour une
fonctionnalité nouvelle et autonome, et des PR de fidélité de mise en page 5 à 10 fois plus
lentes par ligne. On recalibre à chaque remesure ; on donne des fourchettes ; on précise la part
parallélisable. Une estimation qui oublie un domaine (localisation, accessibilité, matériel…)
est corrigée et l'erreur est écrite dans l'historique.

## Les stades

| Stade | Porte |
|---|---|
| **pré-alpha** | le squelette tourne ; les flux principaux ne sont pas encore complets |
| **alpha** | **la porte des flux essentiels** : chaque flux quotidien d'un utilisateur typique passe de bout en bout sur la plateforme principale, enregistrement et réouverture compris (« partiel » = imparfait mais complet) |
| **bêta** | les manques marqués **B** dans `docs/gaps.md` sont fermés (fidélité des fichiers réels, stabilité, etc.) |
| **1.0** | la préparation « praticien courant » atteint l'objectif fixé par le propriétaire ; plus aucun bogue de perte de données connu |

La porte alpha est une **table** dans `docs/roadmap.md` (flux / marche de bout en bout ? /
preuves / heures). Le stade affiché dans `ROADMAP.md` suit cette table, pas l'enthousiasme.

## Sans logiciel de référence

La méthode s'applique à un logiciel original : le « catalogue » devient le **cahier des
charges** (une ligne par fonction attendue : `Domaine|Groupe|Fonction|id`), les docs de parité
deviennent des docs de **conformité** à ce cahier, les tests de comportement figent les
décisions de conception au lieu des observations. La mesure, le plancher et les trois niveaux
restent identiques.

## Liste de contrôle

- [ ] Le catalogue contient toutes les fonctions observées, même non implémentées.
- [ ] `cargo xtask parity` a été lancé ; `docs/parity-checklist.md` est committé.
- [ ] `PARITY_FLOOR` est relevé quand le chiffre réel monte.
- [ ] Chaque chiffre publié dit s'il est mesuré ou estimé, et comment.
