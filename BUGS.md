# Bugs

Les bugs corrigés sont retirés de ce fichier : leur cause et leur test de
régression sont dans le message du commit qui les corrige.

## Ouvrir un gros coffre prend plusieurs minutes

Relevé lors de l'état des lieux du 2026-10-21. Coffre synthétique (notes de 40 lignes, un
lien `[[…]]` et un tag par ligne), `pyrite-cli` compilé en release, commande
`run --vault DIR --cmd document.inspect` :

| Notes | Ouverture |
|---|---|
| 250 | 0,26 s |
| 500 | 1,2 s |
| 1 000 | 5,8 s |
| 5 000 | 5 min 43 s |

La croissance est quadratique. Cause : `LinkGraph::index_note`
(`crates/engine/src/graph.rs`) appelle `rebuild_incoming()` à chaque note nouvelle, et cette
fonction recalcule tous les rétroliens du coffre. L'ouverture coûte donc N² × liens. En plus,
chaque indexation parcourt toutes les entrées de `incoming` et de `tags`.

Correction attendue : indexer toutes les notes, puis reconstruire les rétroliens une seule
fois. Pour une note ajoutée ensuite, ne résoudre que les liens pendants qui la nomment.
Ajouter un test de régression qui borne le temps d'indexation de quelques milliers de notes,
et une mesure dans `ROADMAP.md`. L'app de bureau gèle pendant ce temps, car `vault.open`
tourne dans le fil de l'interface.

## Une note modifiée hors de Pyrite est écrasée sans prévenir

Vu dans le code lors de l'état des lieux, pas encore reproduit à la main. Pyrite ne surveille
pas le coffre et `file.save` (`crates/engine/src/cmd/file.rs`, puis `io::save_path`) écrit
sans regarder si le fichier a changé sur le disque depuis son ouverture.

Scénario : une note est ouverte dans Pyrite ; un `git pull`, Syncthing ou un autre éditeur la
modifie ; on tape un caractère dans Pyrite ; la sauvegarde automatique (2 s) ou la sauvegarde
à la fermeture réécrit l'ancienne version plus la frappe. La modification externe est perdue
sans message. De même, l'index du coffre (rétroliens, tags, explorateur) ignore les notes
créées, modifiées ou supprimées par un autre programme jusqu'à la réouverture du coffre.

Correction attendue :
1. Retenir la date de modification et la taille du fichier à l'ouverture et à chaque
   sauvegarde.
2. Avant d'écrire, si le fichier a changé, refuser d'écraser et signaler le conflit. La
   commande dit lequel garder ; dans l'app, une boîte de dialogue le demande.
3. Recharger une note ouverte non modifiée quand son fichier change, et réindexer le coffre
   (au retour du focus dans la fenêtre, ou par une surveillance des fichiers).

## Renommer la note ouverte la marque modifiée et crée une étape d'annulation

Noté en passant pendant le jalon des onglets (`plan/STATUS.md`). `file.rename` sur la note
ouverte change `doc.title` : `Session::run` y voit une modification du document, donc la note
passe à « modifiée » et une étape d'annulation « Rename File » apparaît. Annuler cette étape
remet l'ancien titre dans le document sans renommer le fichier. Attendu : renommer n'est pas
une modification du texte (ni marque, ni étape d'annulation).

## Vue Graphe : par grandes zones sémantiques

Cette fonctionnalité est réservée pour plus tard.
Selon moi, la vue Graphe ressemble à un ciel étoilé, avec des constellations. Or, je pense que nous pourrions instaurer une nouvelle vue graphe, avec des "Continents" ou quelque chose
du genre.

Chaque note ferait l'objet d'une "ingestion" par un système d'embeddings. Ainsi, on pourrait aussi définir la distance entre deux notes.

Il serait possible ensuite de départager différentes régions de l'espace vectoriel en fonction de l'ensemble des vecteurs d'embeddings. À partir de cela, on pourrait placer les nœuds
sur le disque de la vue Graphe, et colorier avec des Splines les différentes régions générales de cette vue Graphe.

Les liens faits entre les nœuds (faits avec `[[Mon lien]]`) seraient reliés comme maintenant, mais potentiellement cela ferait de grandes constellations. Imaginons que je fasse un lien
entre [[Jeûne]], [[Super Mario Kart]] et [[Affaire Khadafi]] : cela ferait potentiellement un grand trait dans la vue Graphe, vu que les articles seraient très loin sémantiquement.

Dans un deuxième temps, on pourrait même imaginer implémenter un système de recherche dans cette vue graphe. Le prompt fourni dans le champ de recherche est vectorisé, puis il
est placé sur la vue Graphe. On crée alors un disque autour de ce point, colorié avec un gradient (couleur pastel vers transparent), qui montre *grosso modo* les nœuds qui
sont proches de la notion donnée en prompt. Tout ceci serait calculé en local.

Important : cette fonctionnalité serait disponible uniquement sur les systèmes suffisamment puissants pour pouvoir le supporter.

Que penses-tu de cette idée ?

## Icône de Pyrite dans le gestionnaire graphique

Alt-Tab donne l'icône par défaut (je suis sous XFCE). Pyrite nécessite une icône digne de ce nom, à inventer. Pourrais-tu me proposer plusieurs alternatives
très différentes pour Pyrite ?

## Menu déroulant bouton droit sur texte sélectionné
