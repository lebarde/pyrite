---
tags: [notion, rust]
english: "[[Sharing the work]]"
---
Un ordinateur a plusieurs cœurs, et un programme n'en utilise qu'un si on ne lui dit rien. Le lui dire est facile ; les ennuis commencent quand deux *threads*, deux ouvriers, touchent la même chose au même instant. Ces bugs-là se montrent un jour sur cent, jamais quand on regarde.

Rust les refuse dès la compilation, avec une règle que vous connaissez déjà : beaucoup de lecteurs, ou un seul écrivain ([Demander, ne pas faire](Demander,%20ne%20pas%20faire.md)). Elle vaut aussi entre threads. Un type qu'il serait dangereux de partager n'a pas la marque qu'il faut (`Send`, `Sync`), et le code qui le partage ne compile pas. D'où la tranquillité avec laquelle on écrit ceci :

```rust
std::thread::scope(|scope| {
    scope.spawn(|| read(first_half));
    scope.spawn(|| read(second_half));
}); // ici, les deux ont fini
```

`scope` attend ses threads avant de continuer ; ils peuvent donc lire ce qui appartient à la fonction sans le lui prendre.

Deux habitudes font le reste dans Pyrite :

- **Distribuer ce qui ne dépend de rien.** Lire une note ne demande que son texte : mille notes se lisent dans n'importe quel ordre. Les ranger dans l'index modifie l'index ; un seul ouvrier le fait, ensuite. Le plus long est dans la première partie.
- **Rendre les réponses dans l'ordre.** [`parallel::map`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/parallel.rs) renvoie ses résultats dans l'ordre de départ, quel que soit le thread arrivé le premier. Le même coffre donne le même index sur un cœur et sur seize, et un bug vu sur une machine se voit sur les autres.

En dessous de 64 éléments, elle ne prend pas cette peine : démarrer un thread coûte plus que lire quelques notes. Et dans un navigateur, où Pyrite n'a pas de threads, la même fonction fait le travail toute seule.

Rencontré dans [Un coffre s'ouvre](../Visites/Un%20coffre%20s'ouvre.md) et [Un agent demande](../Visites/Un%20agent%20demande.md).
