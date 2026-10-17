# Définition de « fini »

Une tâche est finie quand **tout** ceci est vrai. Pas avant.

## Pour toute tâche

- [ ] `cargo xtask ci` est vert (fmt, clippy, tests, actifs, couches, docs, parité, wasm).
- [ ] Le changement est committé avec l'identifiant de tâche ; rien d'utile ne reste non committé.
- [ ] Aucun `unwrap`/`expect`/`panic`/indexation en production ; aucune entrée externe sans borne.
- [ ] Les docs de progression touchées ont leur ligne de statut et leur historique à jour.
- [ ] `plan/STATUS.md` dit ce qui est fait et ce qui vient ensuite.

## Pour une fonctionnalité

- [ ] C'est une commande (ou plusieurs), avec libellé, emplacement, paramètres, **exemple qui
      marche**, raccourci s'il y en a un, condition `enabled` avec raison.
- [ ] Le comportement observé est écrit dans la doc de parité et **figé par un test**.
- [ ] Undo restaure, une erreur ne change rien (tests de structure verts).
- [ ] Elle est branchée dans l'interface et **regardée** (capture), comparée à la référence.
- [ ] Un agent peut la lancer et la vérifier (`document.inspect` expose ce qu'il faut).
- [ ] `docs/gaps.md`, la doc de parité, le journal de `ROADMAP.md` sont à jour ;
      `docs/parity-checklist.md` régénéré ; plancher relevé si possible.

## Pour une correction de plantage

- [ ] Un test de régression échouait avant et passe après.
- [ ] Les autres occurrences du motif sont corrigées.
- [ ] La charge utile générique a rejoint `hostile_params_never_panic` si pertinent.

## Pour un format de fichier

- [ ] Écrit d'après une spécification publique (citée).
- [ ] Tests d'aller-retour et de fichiers hostiles.
- [ ] Ce qui n'est pas compris est préservé, pas jeté en silence.

## Pour un actif

- [ ] Original (de préférence en code) ou sous licence libre compatible.
- [ ] Une ligne dans `ATTRIBUTION.md`, dans le même commit.
