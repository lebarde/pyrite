## Cliquer sur un lien orphelin doit créer le fichier markdown correspondant

Le fichier correspondant doit être créé à l'emplacement par défaut (si défini dans Pyrite).
Sinon, il est créé à la racine du Vault.

> **Corrigé.** Cause : `link.followLink` ouvrait le chemin du lien sans vérifier qu'il existe, et
> l'ouverture échouait. Désormais, dans un coffre, une cible introuvable crée la note vide puis
> l'ouvre : au chemin du lien s'il nomme des dossiers (`[[Projets/Plan]]`, dossiers créés), sinon
> dans le dossier des nouvelles notes. Pyrite n'a pas encore ce réglage (« emplacement par défaut »,
> à venir avec le panneau de réglages, gap #7) : c'est la racine du coffre, via une seule fonction
> (`cmd::links::new_note_folder`) que le réglage remplacera. Une note non enregistrée n'est jamais
> perdue (refus avant toute création), un chemin hors du coffre est refusé.
> Test : `following_an_unresolved_link_creates_the_note`.

## Actions d'édition à fixer

Dans l'éditeur de Pyrite, les actions suivantes ne fonctionnent pas :

- Ctrl + flèche droite/gauche (next word, previous word)
- Ctrl + flèche haut/bas (next paragraph, previous paragraph)
- Ctrl + Suppr/Delete-Backward (delete next/back word)
- Ctrl + Shift + flèches (étendre la sélection)

> **Corrigé.** Cause : aucune commande n'était liée à ces touches (seuls Gauche/Droite, Début/Fin
> et Ctrl+Début/Fin existaient), et Ctrl+Haut était pris par « Toggle Fold ». Nouvelles commandes :
> `caret.wordLeft` / `caret.wordRight` (Ctrl+←/→), `caret.paragraphUp` / `caret.paragraphDown`
> (Ctrl+↑/↓, début de paragraphe en sautant les lignes vides), `text.deleteWordBackward` /
> `text.deleteWordForward` (Ctrl+Retour arrière / Ctrl+Suppr). Ctrl+Maj+flèches étend la sélection
> par le mécanisme existant (Maj + une touche de déplacement). « Toggle Fold » n'a plus de
> raccourci (toujours dans la palette). Sur macOS, Option remplace Ctrl pour les mots, et
> Cmd+←/→ va en début/fin de ligne. Tests : `word_moves_skip_spaces_then_one_word_or_punctuation_run`,
> `paragraph_moves_go_to_paragraph_starts_over_blank_lines`, `delete_word_backward_and_forward`,
> `ctrl_keys_move_and_delete_by_word_and_paragraph` (UI).
