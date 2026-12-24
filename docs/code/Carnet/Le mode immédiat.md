---
tags: [notion, egui]
english: "[[Immediate mode]]"
---
Avec la plupart des bibliothèques de fenêtres, on crée un bouton, on le garde, et on le modifie plus tard. Deux choses doivent alors rester d'accord, vos données et l'objet qui les montre, et une bonne part des bugs vient de ce qu'elles ne le sont plus.

Avec egui, la bibliothèque qui dessine Pyrite, il n'y a pas de bouton à garder. Le programme exécute une fonction qui dit, de haut en bas, *ici un texte, ici un bouton*, et il recommence à chaque image :

```rust
if ui.button("Enregistrer").clicked() {
    enregistrer();
}
```

Cette ligne dessine le bouton **et** dit si l'on vient de cliquer dessus. Rien ne relie le bouton de cette image à celui de l'image d'avant, sinon un identifiant qu'egui calcule tout seul.

Ce que cela change quand on lit Pyrite :

- **Rien ne rafraîchit l'écran.** Modifiez la session, et l'image suivante le montre. Vous chercherez en vain le code qui met le titre à jour après un renommage.
- **Une vue ne garde que ce que la session ne peut pas savoir** : jusqu'où elle a défilé, le texte à moitié tapé dans un champ, des mises en page conservées pour aller plus vite.
- **L'ordre du code est l'ordre à l'écran**, et de deux choses au même endroit, c'est la dernière dessinée qui reçoit le clic.
- **Une image doit coûter peu.** Elle est refaite à chaque rafraîchissement de l'écran tant que quelque chose bouge ; une vue ne travaille donc que sur ce qui est visible. Au repos, aucune image n'est dessinée.

Dans Pyrite, [`App::window`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/frame.rs) est cette fonction, pour toute la fenêtre. Rencontré dans [Un clic devient une action](../Visites/Un%20clic%20devient%20une%20action.md) et [Une lettre arrive sur le disque](../Visites/Une%20lettre%20arrive%20sur%20le%20disque.md).
