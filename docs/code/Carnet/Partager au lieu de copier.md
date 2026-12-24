---
tags: [notion, rust]
english: "[[Sharing instead of copying]]"
---
En Rust, chaque valeur a un propriétaire, et elle est libérée quand il s'en va. C'est ainsi que le langage se passe de ramasse-miettes. Mais à qui appartient une ligne qui se trouve à la fois dans la note, dans dix étapes d'annulation et dans le cache du dessin ?

`Arc` répond : à personne et à tout le monde. C'est une étiquette comptée. En faire une de plus ne coûte presque rien, on ajoute seulement un au compte ; la ligne elle-même est libérée quand la dernière étiquette s'en va.

```rust
let mut line = Arc::new(String::from("Buy bred"));
let kept = Arc::clone(&line); // la même ligne, deux étiquettes
```

En contrepartie, ce qui est partagé ne s'écrit pas : les autres verraient leur ligne changer entre leurs mains (la même règle que dans [Demander, ne pas faire](Demander,%20ne%20pas%20faire.md)). On écrit donc dans une copie, et seulement s'il le faut. `Arc::make_mut` fait exactement cela : si vous tenez la seule étiquette, écrivez ; sinon, voici une copie à vous.

```rust
Arc::make_mut(&mut line).insert(7, 'a');
// line : "Buy bread", kept : "Buy bred"
```

Dans Pyrite, un [`Document`](https://github.com/lebarde/pyrite/blob/main/crates/model/src/lib.rs) est une liste de telles lignes, `Vec<Arc<Block>>`. Garder la note avant chaque commande copie la liste des étiquettes, pas le texte. Cela prend environ une milliseconde sur une note de 200 000 lignes, et c'est pourquoi Pyrite peut promettre qu'une commande qui échoue ne change rien : l'ancienne note est toujours sous la main.

Il y a un second usage, moins attendu. Deux étiquettes de la même ligne sont la même adresse en mémoire ; *cette ligne a-t-elle changé ?* trouve donc sa réponse sans qu'on la lise. `Arc::ptr_eq` pose cette question partout dans l'éditeur.

Rencontré dans [Une lettre arrive sur le disque](../Visites/Une%20lettre%20arrive%20sur%20le%20disque.md).
