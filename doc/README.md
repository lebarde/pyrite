# La Méthode Forge

**Construire un logiciel complet en Rust — de l'architecture à la dernière fonctionnalité —
avec des agents IA, sans jamais perdre le travail de l'utilisateur, et en mesurant honnêtement
le chemin parcouru.**

La Méthode Forge est extraite de l'analyse de *WordCraft*, un traitement de texte en pur Rust
visant la parité avec un logiciel de référence du marché (≈ 89 000 lignes, 15 crates, 433
commandes, 850 tests, construit en grande partie par des agents). Elle en généralise les
pratiques pour **n'importe quel logiciel ambitieux** : éditeur, tableur, outil graphique,
logiciel de montage, IDE, outil métier… qu'il clone un logiciel existant (parité) ou qu'il
suive son propre cahier des charges.

Ce dossier est **autonome** : il ne dépend pas de WordCraft. Il contient la doctrine, le
processus, un squelette de projet **qui compile et passe toutes ses portes**, les listes de
contrôle et les consignes prêtes à donner aux agents.

---

## Les dix idées en une page

1. **Ne jamais planter.** Aucun chemin de panique dans le code de production ; toute entrée
   externe est hostile ; un filet de sécurité restaure le document. → [doc/01](doc/01-never-crash.md)
2. **Des couches étanches, vérifiées par un outil.** Le moteur ne connaît pas l'interface ;
   l'interface est remplaçable. → [doc/02](doc/02-architecture-en-couches.md)
3. **Tout est une commande.** Un identifiant stable par action ; l'interface, le clavier, la
   palette, la CLI, le canal de contrôle et les agents passent par la même fonction. → [doc/03](doc/03-tout-est-commande.md)
4. **Une transaction par commande.** Annulation gratuite, retour arrière sur erreur, frappe
   regroupée, macros. → [doc/04](doc/04-session-undo-transactions.md)
5. **Salle blanche.** On observe le logiciel de référence de l'extérieur ; on ne copie ni son
   code, ni ses textes, ni ses images. → [doc/05](doc/05-clean-room-et-actifs.md)
6. **La parité se mesure.** Un catalogue des fonctions de la référence, comparé au registre :
   le pourcentage est calculé, et ne peut que monter. → [doc/06](doc/06-parite-mesuree.md)
7. **Conçu pour être piloté.** CLI, canal JSON local à clé, serveur MCP, accès fichiers
   confiné : un agent peut tout faire et vérifier son travail. → [doc/07](doc/07-pilotage-par-agents.md)
8. **Des tests qui couvrent ce qu'on n'a pas encore écrit.** Les tests de structure
   s'appliquent automatiquement à chaque nouvelle commande. → [doc/08](doc/08-strategie-de-tests.md)
9. **Une seule porte, en Rust.** `cargo xtask ci` avant chaque commit, identique en CI. → [doc/09](doc/09-outillage-xtask-ci.md)
10. **Des documents de progression honnêtes.** Mesuré ≠ estimé ; chaque manque a une ligne,
    une preuve et un coût. → [doc/10](doc/10-docs-de-progression.md)

Le [MANIFESTE](MANIFESTE.md) les développe en règles non négociables.

---

## Carte du dossier

```text
.
├── README.md                 ← vous êtes ici
├── MANIFESTE.md              les règles non négociables, en une page
├── doc/                      LA DOCTRINE : le pourquoi et le comment de chaque principe
│   ├── 01-never-crash.md
│   ├── 02-architecture-en-couches.md
│   ├── 03-tout-est-commande.md
│   ├── 04-session-undo-transactions.md
│   ├── 05-clean-room-et-actifs.md
│   ├── 06-parite-mesuree.md
│   ├── 07-pilotage-par-agents.md
│   ├── 08-strategie-de-tests.md
│   ├── 09-outillage-xtask-ci.md
│   ├── 10-docs-de-progression.md
│   ├── 11-ui-mince.md
│   ├── 12-persistance-et-recuperation.md
│   ├── 13-performance.md
│   ├── 14-multiplateforme-wasm-release.md
│   └── 15-securite.md
├── process/                  LE PROCESSUS : du premier jour à la version 1.0
│   ├── 00-cycle-de-vie.md
│   ├── phase-0-cadrage.md … phase-5-release-et-maintenance.md
│   ├── recette-fonctionnalite.md, recette-correction-crash.md, recette-observation.md
│   ├── protocole-agent-autonome.md
│   ├── travail-parallele.md
│   └── definition-of-done.md
├── templates/                LE SQUELETTE : un projet complet, généré en une commande
├── outils/scaffold.md        le générateur (Rust, sans dépendance)
├── checklists/               les listes de contrôle à cocher
├── exemples/                 la méthode appliquée à un autre logiciel, pas à pas
└── annexes/                  consignes pour agents, glossaire, sources, FAQ
```

## Par où commencer

| Vous voulez… | Lisez |
|---|---|
| Comprendre la méthode en 20 minutes | ce README, le [MANIFESTE](MANIFESTE.md), [process/00-cycle-de-vie.md](process/00-cycle-de-vie.md) |
| Démarrer un projet maintenant | [templates/README.md](templates/README.md) (15 minutes jusqu'au premier commit vert), puis [process/phase-0-cadrage.md](process/phase-0-cadrage.md) |
| Confier le projet à des agents | [annexes/consignes-agents.md](annexes/consignes-agents.md) et [process/protocole-agent-autonome.md](process/protocole-agent-autonome.md) |
| Ajouter une fonctionnalité | [process/recette-fonctionnalite.md](process/recette-fonctionnalite.md) et [checklists/nouvelle-commande.md](checklists/nouvelle-commande.md) |
| Corriger un plantage | [process/recette-correction-crash.md](process/recette-correction-crash.md) |
| Voir la méthode sur un cas concret | [exemples/fil-rouge-sheetcraft.md](exemples/fil-rouge-sheetcraft.md) |
| Savoir d'où vient chaque règle | [annexes/sources-wordcraft.md](annexes/sources-wordcraft.md) |

## Pour qui

- **Le propriétaire du projet** (vous) : il fixe la cible, tranche les décisions qui lui
  reviennent (licence, publication, secrets), relit et fusionne.
- **Les agents de développement** : ils lisent `AGENTS.md` au début de chaque session et
  avancent seuls, tâche par tâche, en gardant les portes vertes.
- **Les contributeurs humains** : mêmes règles que les agents. Une règle qui gêne un humain
  gêne aussi un agent ; on la change dans `AGENTS.md`, pas au cas par cas.

## Adapter la méthode

La méthode est pensée pour la **parité avec un logiciel de référence**, parce que c'est le cas
le plus exigeant (la cible est connue, immense, et l'utilisateur compare). Sans logiciel de
référence, remplacez « le catalogue des fonctions de la référence » par « le catalogue des
fonctions du cahier des charges » : tout le reste s'applique tel quel (voir
[doc/06](doc/06-parite-mesuree.md#sans-logiciel-de-référence)).

Elle est écrite pour Rust ; les principes (commandes, couches, transactions, salle blanche,
mesure, pilotage) valent pour d'autres langages, mais les outils fournis sont en Rust.
