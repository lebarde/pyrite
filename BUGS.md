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

## Icône de Pyrite dans le gestionnaire graphique

Alt-Tab donne l'icône par défaut (je suis sous XFCE). Pyrite nécessite une icône digne de ce nom, à inventer. Pourrais-tu me proposer plusieurs alternatives
très différentes pour Pyrite ?

*2026-10-21 : cinq pistes proposées (A cube strié, B pyritoèdre, C pierre à feu, D P taillé, E cristal de notes) ; B est installée en attendant le choix (`crates/ui/src/app_icon.rs`).*
