---
tags: [notion, rust]
english: "[[Asking, not doing]]"
---
En Rust, une valeur peut avoir beaucoup de lecteurs, ou un seul écrivain, jamais les deux à la fois. Le compilateur le vérifie ; cette partie du compilateur s'appelle le *borrow checker*, le « contrôleur des emprunts ». `&Session` est une carte de lecteur, `&mut Session` celle de l'écrivain.

Dessiner une note, c'est la lire de partout : ses lignes, ses options, son thème. La fonction qui dessine tient donc une carte de lecteur du début à la fin, et pendant ce temps personne ne peut écrire. Un clic découvert au milieu du dessin ne peut pas ouvrir une autre note sur-le-champ : la page changerait sous le crayon.

D'où une forme que vous retrouverez dans toutes les vues de Pyrite : la vue renvoie ce qu'on lui a **demandé**, et celui qui l'a appelée le fait une fois le dessin terminé.

```rust crates/ui/src/panes.rs
if let Some(action) = self.editor.show(ui, &mut self.look, &self.session) {
    self.act(ctx, action);
}
```

La première ligne lit la session ; quand l'accolade s'ouvre, la lecture est finie, et la deuxième peut écrire. Les choses demandées sont de simples valeurs, `Action` pour l'éditeur, `GraphAsk` pour le graphe, `CanvasAsk` pour un canevas.

On dirait une contrainte, et c'en est une. Mais on peut ainsi tester une vue en lisant ce qu'elle répond, et l'on ne se demande jamais qui modifie la note pendant qu'on la dessine : personne.

Rencontré dans [Un clic devient une action](../Visites/Un%20clic%20devient%20une%20action.md).
