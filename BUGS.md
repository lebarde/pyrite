# Bugs

Les bugs corrigés sont retirés de ce fichier : leur cause et leur test de
régression sont dans le message du commit qui les corrige.

## Ouverture : onglets par défaut

À l'ouverture de Pyrite, on doit trouver les onglets récemments ouverts. Cela doit faire l'objet d'une option dans les Settings.

## Vue Graphe : option "this note" et "everything"

Lorsqu'on clique sur l'icône de la vue graphe :
- Si une note est déjà ouverte dans l'onglet actuel, ouvrir la vue graphe sélectionnée sur la note actuelle. La profondeur par défaut est 2, et cette option doit
pouvoir être ajustée dans les Settings.
- Si aucune note n'est ouverte dans l'onglet actuel, ouvrir la vue graphe générale.
- Vérifier que s'il n'y a pas de Vault, on doit afficher une *jolie* page qui montre un joli graphique (image SVG non cliquable) et qui explique que plus tard,
votre Coffre permettra l'affichage d'un joli graphe permettant de naviguer dans vos connaissances (reformuler, aussi).

Important : Si on clique sur `Ctrl + Icône Vue Graphe`, alors ouvrir la vue graphe générale dans un nouvel onglet.

## Vue Graphe : zoom

On devrait pouvoir zoomer dans la vue graphe (commande ?).

## Vue Graphe : options sur les nœuds du graphe

Lorsqu'on clique bouton droit sur un nœud du graphe, il faut faire apparaître diverses options :
- Tout en haut du menu déroulant, afficher le titre de l'article / nœud
- Ouvrir dans un nouvel onglet
- Déplacer le fichier vers...
- Supprimer le fichier (en couleur d'exergue, en bas du menu déroulant)
- Copier le chemin > (En tant qu'URL Obsidian/Pyrite / depuis le dossier du coffre / depuis la racine du système) (cela fait donc trois commandes)

## Commandes : chaque commande doit avoir son icône SVG

Les commandes appelées à divers endroits de Pyrite doivent chacune avoir son icône. Ainsi, lorsqu'on fait un bouton droit quelque part, le menu doit afficher l'icône et le libellé de
la commande.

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
