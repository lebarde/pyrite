# Recette : observer le logiciel de référence (boîte noire)

Comment savoir ce que fait la référence **sans rien copier**. Règles :
[doc/05](../doc/05-clean-room-et-actifs.md).

## Préparer

- Noter la **version exacte** de la référence et la plateforme.
- Créer un dossier local `plan/observations/<date>-<sujet>/` (ignoré par git).
- Fabriquer une **entrée synthétique minimale** : le plus petit document qui montre le
  comportement (trois paragraphes, une liste de deux éléments, un tableau 2×2). Nos textes à
  nous (« alpha », « beta », « gamma »).

## Observer

1. Faire la suite d'actions dans la référence, **lentement**, en notant chaque touche ou clic.
2. Lire le résultat de la façon la plus **structurelle** possible : le texte de chaque
   paragraphe, son style, sa position ; l'état des menus (grisé ?) ; la sélection après coup ;
   le nombre d'étapes d'annulation (annuler une à une et compter).
3. Pour l'interface ou le rendu : capture **de la fenêtre seule** (par identifiant de fenêtre ;
   jamais l'écran entier, la machine fait autre chose), rangée dans le dossier d'observation.
4. Varier **un** paramètre à la fois (au début / au milieu / à la fin ; vide / plein ; avec /
   sans sélection) : les comportements surprenants sont aux bords.
5. Pour les limites numériques (« de 1 à 200 »), tester les bornes ; si on ne les a pas
   testées, l'écrire (« the exact numerical limits have not been compared »).

## Ne pas faire

- Ouvrir un fichier de l'installation de la référence (même « juste pour voir » un modèle).
- Committer un fichier enregistré par la référence, ou une capture.
- Recopier un message, un texte d'aide, une infobulle.
- Piloter la référence par des frappes automatiques sur une machine partagée (on vole le focus).

## Écrire

Dans la doc de parité du domaine, en nos mots, une ligne par comportement, avec le test qui le
figera :

```markdown
| Backspace at the start of a list item | 1st: number removed, indent kept; 2nd: Normal paragraph — **not** joined to the one above | `backspace_at_the_start_of_an_item_removes_the_number_then_the_indent` |
```

Et pour le catalogue : les noms des fonctions observées, avec l'emplacement (zone, groupe) et
l'identifiant choisi.

## Comparer notre logiciel

Faire la même suite par notre CLI ou le canal de contrôle (scriptable, reproductible), lire
`document.inspect`, prendre la capture sans écran, mettre côte à côte. L'écart devient un test
qui échoue, puis une correction.
