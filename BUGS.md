## Arrow up/down and PgUp/PgDown not working

In the main text field, these keys are not working correctly.

> **Fixed (G4.3).** Cause: no command was bound to Up/Down/Page Up/Page Down. The editor now moves
> by visual rows from its layout (`select.set`); `caret.up` / `caret.down` exist for agents.
> Tests: `up_and_down_move_the_caret_between_lines` (ui), `up_and_down_keep_the_column_and_stop_at_the_ends`.

## Command Palette : les flèches haut/bas et PgUp/Down ne font pas défiler

> **Corrigé (G4.3).** La sélection bougeait mais la liste ne défilait pas jusqu'à elle, et PgUp/PgDn
> n'étaient pas gérés ; la fenêtre avait aussi une hauteur figée. Test : `the_palette_moves_with_arrows_and_runs_with_enter`.

## Valider une commande 

> **Corrigé (G4.3), à confirmer.** Entrée exécute la commande sélectionnée (touche consommée avant le
> champ de saisie) ; une commande à paramètres obligatoires ouvre une saisie des paramètres (JSON
> pré-rempli avec l'exemple) au lieu d'échouer. Tests : `the_palette_moves_with_arrows_and_runs_with_enter`,
> `the_palette_asks_for_required_parameters`.

## Replace : erreur

1. Je tape du texte
2. Je sélectionne du texte
3. J'ouvre la Command Palette, Find Replace, Entrée

En bas de la fenêtre, il y a le message suivant : "bad parameters: `find` is required or select text first"

Qu'est-ce qui cause ce problème ?

> **Corrigé (G4.3).** Cause : le texte était affiché par des étiquettes egui sélectionnables ; la
> sélection à la souris était celle d'egui, pas celle de la session (`session.sel` restait vide).
> Le nouvel éditeur fait de la sélection souris une vraie sélection (`select.set`). Second défaut
> trouvé au passage : avec une sélection, la palette lançait `find.replace` avec `{}`, et l'absence
> de `replace` remplaçait le texte par du vide (effacement silencieux). `replace` est désormais
> obligatoire et la palette le demande. Test : `replace_without_a_replacement_changes_nothing`.
