# Bugs

Les bugs corrigés sont retirés de ce fichier : leur cause et leur test de
régression sont dans le message du commit qui les corrige.

## Barre d'outils incohérente

La barre d'outils est incohérente : il y a une icône "Bold" uniquement, ainsi que "Commands", "Dark", "Read".

Il faut créer une barre secondaire (avec son sélecteur CSS, probablement), en bas de l'écran. Cette barre aura les raccourcis de structure Markdown.

Cette barre secondaire doit pouvoir être cachée, avec son option dans Settings -> Éditeur.

Dans la barre d'outils du haut, il faut supprimer "Dark". "Read" doit être conservé. Créer des icônes SVG dans le code Rust.

> **Corrigé.** Cause : la barre du haut mélangeait des icônes (Nouveau, Annuler, Rétablir, Gras) et
> des boutons texte (Commands…, Dark, Read). Désormais :
> - **Barre du haut** : Nouvelle note, Annuler, Rétablir | Palette de commandes, Réglages, et à
>   droite le livre de la vue Lecture (un crayon pour revenir à l'édition). « Dark » est supprimé
>   (Réglages › Appearance, ou la commande `appearance.toggleScheme`).
> - **Barre de mise en forme** (nœud CSS `formatbar > button`), en bas, au-dessus de la barre
>   d'état : gras, italique, barré, surligné, code | titre (menu H1–H6, texte normal), citation,
>   listes à puces, numérotée, à cocher, bloc de code | wikilien (sur le texte sélectionné).
>   Grisée en vue Lecture et dans un onglet vide.
> - **Réglages › Editor › Show formatting bar** la cache : commande `appearance.toggleFormatBar`,
>   enregistrée dans `.pyrite/appearance.json`. Les réglages sont une nouvelle fenêtre
>   (`workspace.openSettings`, `Mod+,`, bouton engrenage) dessinée à partir de la description que
>   renvoie la commande : chaque réglage y nomme la commande qui le change.
> - **Icônes** : des chemins SVG écrits dans le code Rust (`crates/ui/src/icons.rs`, grille
>   24 × 24, `M L H V C Q Z`), lus par un petit interpréteur et tracés dans la couleur du thème ;
>   aucun fichier image, aucune dépendance ajoutée.
>
> Tests : `the_formatting_bar_is_hidden_from_the_settings` (UI),
> `every_setting_is_a_command_that_accepts_its_values`, `paths_are_read_like_svg`,
> `every_icon_is_a_drawable_path_on_the_grid`, `broken_paths_never_panic`.

## Vault par défaut

Lorsque l'on lance `pyrite` (cli ou non), il faut que le vault par défaut soit le dernier vault ouvert. Il faut donc enregistrer cette donnée dans `.cache/pyrite/` ou
dans le fichier correspondant selon le système d'exploitation.

Créer une commande du type --vault-this-directory (choisis un nom cohérent).

> **Corrigé.** Cause : rien ne retenait les coffres ouverts ; sans `--vault`, l'app et la CLI
> démarraient sans coffre. Désormais :
> - chaque coffre ouvert (`vault.open`, par l'app, la CLI ou le sélecteur) est retenu dans le
>   dossier cache de l'utilisateur : `~/.cache/pyrite/vaults.json` (ou `$XDG_CACHE_HOME/pyrite/`),
>   `~/Library/Caches/Pyrite/` sur macOS, `%LOCALAPPDATA%\Pyrite\` sur Windows ;
>   `PYRITE_CACHE_DIR` le déplace. Les 20 derniers, le plus récent en tête ;
> - au lancement, `pyrite` et `pyrite-cli` (`run`, `serve`, `mcp` sans racines) rouvrent le
>   dernier coffre qui existe encore (commande `vault.openLast`) ; pas si l'on nomme un coffre,
>   une note (`--file`) ou l'exemple (`--sample`) ;
> - `--vault-here` ouvre le dossier courant comme coffre (`--vault DIR` reste), `--no-vault`
>   n'en ouvre aucun ;
> - le sélecteur de coffre (bouton « Switch vault » de l'explorateur, ou les commandes
>   `vault.recent` / `vault.browse` depuis la palette) liste d'abord les coffres récents :
>   un clic rouvre, « Remove from list » oublie (`vault.forget`, le dossier reste).
>
> Tests : `the_last_opened_vault_is_reopened` (moteur), `the_last_vault_opened_is_the_default`
> (CLI), `the_vault_picker_offers_the_recent_vaults` (UI), `a_hostile_list_never_panics`.
