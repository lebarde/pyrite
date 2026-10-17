# 00 · Le cycle de vie d'un projet Forge

De la décision de construire jusqu'à la maintenance d'une version 1.0, six phases. Chacune a
un **but**, des **livrables** et une **porte de sortie** vérifiable. Les phases se chevauchent
(on remesure la parité pendant qu'on développe), mais on ne saute pas une porte.

```text
 Phase 0        Phase 1            Phase 2             Phase 3                 Phase 4            Phase 5
 CADRAGE   ─>   SQUELETTE     ─>   NOYAU          ─>   LARGEUR            ─>   ALPHA → BÊTA  ─>   1.0 ET APRÈS
 (1–3 j)        (1–3 j)            (1–4 sem.)          (le gros du projet)     (stabilité,         (publication,
                                                                               fidélité réelle)    maintenance)
 cible,         scaffold,          vrai modèle,        jalon par jalon :       porte alpha,        signatures,
 référence,     catalogue          formats natifs,     commandes, formats,     corpus réel,        paquets,
 périmètre,     complet,           tranche verticale   interface, parité       stabilité,          remesures,
 décisions      CI verte,          + interface         mesurée                 manques « B »       journal
 du             AGENTS.md          mince
 propriétaire
```

| Phase | Document | Porte de sortie |
|---|---|---|
| 0 · Cadrage | [phase-0-cadrage.md](phase-0-cadrage.md) | la fiche de cadrage est remplie et validée par le propriétaire |
| 1 · Squelette | [phase-1-squelette.md](phase-1-squelette.md) | `cargo xtask ci` vert en CI sur 3 OS ; catalogue complet ; `AGENTS.md` adapté |
| 2 · Noyau | [phase-2-noyau.md](phase-2-noyau.md) | une tranche verticale : créer, éditer, annuler, enregistrer, rouvrir, dans la fenêtre et par MCP |
| 3 · Largeur | [phase-3-largeur.md](phase-3-largeur.md) | les jalons fonctionnels sont faits ; la porte alpha passe |
| 4 · Alpha → bêta | [phase-4-alpha-beta.md](phase-4-alpha-beta.md) | tous les manques « B » de `docs/gaps.md` sont fermés |
| 5 · 1.0 et après | [phase-5-release-et-maintenance.md](phase-5-release-et-maintenance.md) | objectif de préparation atteint ; aucun bogue de perte de données connu |

## Les boucles qui tournent pendant toutes les phases

| Boucle | Fréquence | Document |
|---|---|---|
| **Session d'agent** : lire l'état, prendre une tâche, livrer, mettre à jour | chaque session | [protocole-agent-autonome.md](protocole-agent-autonome.md) |
| **Fonctionnalité** : observer, tester, implémenter, documenter | chaque fonctionnalité | [recette-fonctionnalite.md](recette-fonctionnalite.md) |
| **Plantage** : reproduire, corriger, prouver | dès qu'un plantage est connu (prioritaire) | [recette-correction-crash.md](recette-correction-crash.md) |
| **Observation** de la référence | avant chaque comportement nouveau | [recette-observation.md](recette-observation.md) |
| **Remesure** complète de la parité | à chaque jalon, ou toutes les 2 à 4 semaines | [../doc/06-parite-mesuree.md](../doc/06-parite-mesuree.md) |
| **Revue et fusion** des PR | en continu (propriétaire) | [../checklists/revue-pr.md](../checklists/revue-pr.md) |
| **Travail parallèle** de plusieurs agents | quand le projet s'y prête | [travail-parallele.md](travail-parallele.md) |

## Les rôles

| Rôle | Responsabilités |
|---|---|
| **Propriétaire** | la cible et le périmètre ; les décisions irréversibles (licence, publication, dépôts, secrets, argent, télémétrie, dépendances non permissives) ; la revue et la fusion ; l'usage réel du logiciel et les retours |
| **Agent principal** | suit `plan/STATUS.md`, découpe les jalons en tâches, livre, tient les docs à jour, remesure |
| **Agents spécialisés** (parallèles) | possèdent une ou deux crates (formats, mise en page, interface, langues…) le temps d'une tâche |
| **Utilisateurs précoces** | rapports de bogues, fichiers réels (synthétisés), demandes de parité |

## Ce qui ne change jamais d'une phase à l'autre

Le [MANIFESTE](../MANIFESTE.md) : ne jamais planter, tout est commande, couches étanches,
salle blanche, chiffres honnêtes, porte verte, docs à jour.
