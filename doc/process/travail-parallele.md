# Travail parallèle de plusieurs agents

Les couches et le registre de commandes rendent le projet très parallélisable (WordCraft estime
70 à 80 % de son travail restant parallélisable). Encore faut-il éviter que les agents se
gênent.

## Règles

1. **Un agent possède une ou deux crates** le temps d'une tâche, et ne modifie qu'elles (plus
   les docs de son domaine). Les points de contact partagés (registre `cmd/mod.rs`, `catalog.rs`,
   `ROADMAP.md`) se modifient par petites insertions, faciles à fusionner.
2. **Un `CARGO_TARGET_DIR` par agent** (`/tmp/target-agent-3`) : pas de verrou sur le dossier
   de build, pas de recompilations croisées. Le supprimer en fin de tâche (disque).
3. **Une branche et une PR par tâche**, petites et indépendantes ; la PR dit quelles crates
   elle touche.
4. **Vérifier les PR ouvertes** avant de commencer (`gh pr list`) : pas de travail en double.
5. **Profils isolés** pour tout ce qui se lance (`{{APP}}_PROFILE_DIR=/tmp/profile-agent-3`,
   `{{APP}}_NO_PREFS=1`) et **ports de contrôle distincts** : les agents ne partagent ni
   préférences, ni clés, ni copies de secours.
6. **Pas de pilotage d'interface au clavier** sur la machine partagée : captures sans écran,
   canal de contrôle.

## Bon découpage

| Bon (indépendant) | Mauvais (collisions) |
|---|---|
| agent A : lecteur du format X (`formats`) ; agent B : dialogue Y (`ui`) ; agent C : langue Z (catalogue i18n) | deux agents sur la mise en page en même temps |
| une commande par agent dans des modules `cmd/` différents | deux agents qui renomment des identifiants |
| un agent « docs » qui remesure pendant que les autres livrent | un agent qui refond `Session` pendant que d'autres ajoutent des commandes |

Les refontes transverses (modèle, `Session`, couches) se font **seules**, entre deux vagues de
travail parallèle.

## Le goulot : la revue

Plus il y a d'agents, plus le propriétaire devient le goulot. Pour le soulager :

- PR petites, avec description standard (preuves cochées, captures) ;
- la porte `cargo xtask ci` fait la revue mécanique ; le propriétaire relit le sens ;
- un plafond de PR ouvertes par agent (par exemple 3) ;
- un agent « intégrateur » peut rebaser, résoudre les conflits de docs et préparer les fusions,
  sans fusionner lui-même si c'est une décision du propriétaire.

Liste de contrôle de revue : [`../checklists/revue-pr.md`](../checklists/revue-pr.md).
