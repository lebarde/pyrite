---
tags: [notion, egui]
english: "[[From characters to glyphs]]"
---
Un texte est une suite de caractères. Une police contient des dessins, qu'on appelle des *glyphes*. Entre les deux, il y a plus à faire qu'on ne croit :

- **Choisir la police.** Le gras n'est pas une épaisseur ajoutée aux lettres : c'est un autre fichier, avec d'autres dessins. Pyrite le prend quand la graisse demandée par le style est de 600 ou plus. Si la police n'a pas un caractère (un emoji, une lettre arabe), on en essaie d'autres, dans l'ordre.
- **Choisir les glyphes.** Un caractère ne fait pas toujours un dessin. `é` peut s'écrire avec deux ; une lettre arabe change de forme selon ses voisines.
- **Les placer.** Chacun a sa largeur, et passe à la rangée suivante quand il n'y a plus de place, entre deux mots si possible.

C'est egui qui fait ce travail, et il donne au résultat un nom d'imprimeur, *galley*, la « galée » : le plateau de métal sur lequel on composait les lignes de plomb. Un [`Layout`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/editor/layout.rs) de Pyrite contient le galley d'une ligne, et ce qu'il faut dessiner par-dessus. Un galley répond aux questions que l'on pose à un texte en place : quel caractère est sous ce point, où va le curseur avant celui-là, quelle est la hauteur du tout ?

Les dessins eux-mêmes sont faits une seule fois, pour chaque glyphe à chaque taille, et rangés dans une grande image, l'*atlas*. Écrire une lettre, c'est en recopier un petit rectangle.

Ce qu'il faut retenir pour lire l'éditeur : fabriquer un galley est lent, le peindre est rapide. On garde donc le galley tant que son texte, sa largeur, son thème et ses polices sont les mêmes : cette liste, avec quelques détails de plus, c'est `LayoutKey`.

Rencontré dans [Une ligne devient des pixels](../Visites/Une%20ligne%20devient%20des%20pixels.md) et [Un clic devient une action](../Visites/Un%20clic%20devient%20une%20action.md).
