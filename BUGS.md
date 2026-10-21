# Bugs

Les bugs corrigés sont retirés de ce fichier : leur cause et leur test de
régression sont dans le message du commit qui les corrige.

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

## Démarrage : dimension de la fenêtre

Au démarrage de Pyrite, la fenêtre doit être dans l'état dans lequel elle était à la fermeture : maximisée, ou bien fenêtrée (avec dimension et placement, de préférence).

## Mode Plein Écran

En appuyant sur F11, on doit passer en mode Plein Écran.
Il faut avoir deux modes Plein écran possibles (choisir dans Settings) :
- Plein Écran normal (on garde les colonnes, etc.)
- Focus Mode

Le Focus Mode doit être paramétrable dans les Settings : griser ou non les paragraphes différents du paragraphe actif, possibilité ou non de supprimer des caractères (pour s'interdire
de supprimer du texte, façon NanoWriMo), centrer verticalement ou non la ligne active (avec le curseur).
Par défaut, le Focus Mode doit être paramétré ainsi :

- Paragraphes normaux ;
- Suppression autorisée ;
- Non centré verticalement (la ligne active est plutôt vers le bas de l'écran)
