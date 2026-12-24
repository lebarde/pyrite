---
tags: [notion, rust]
english: "[[Errors are values]]"
---
Dans beaucoup de langages, une erreur est *lancée* : elle sort de la fonction sans prévenir, et quelqu'un, plus haut, la rattrapera peut-être. En lisant une ligne de code, on ne peut pas savoir si elle peut mal tourner.

En Rust, une erreur est renvoyée, comme n'importe quelle réponse. Une fonction qui peut échouer le dit dans son type, `Result<Pos, ModelError>` : une position, ou la raison pour laquelle il n'y en a pas. Le compilateur avertit celui qui l'ignore. Et comme neuf fois sur dix on se contente de transmettre l'erreur à celui qui nous appelle, cela tient en un caractère, `?` :

```rust
let end = doc.insert_text(caret, "a")?; // raté ? renvoyer l'erreur, tout de suite
```

Quand vous lisez Pyrite, les sorties d'une fonction y sont donc écrites : un `return`, ou un `?`. Il n'y en a pas d'autres.

Reste un cas : le bug, la chose que l'auteur croyait impossible. Rust *panique* alors, et le programme s'arrête. Dans un éditeur, cela emporterait ce que vous étiez en train d'écrire. Pyrite dresse deux murs contre cela :

- **Ne pas en écrire.** `unwrap`, `expect` et `panic!`, les façons habituelles de dire *ceci ne peut pas échouer*, sont interdits par les règles `unwrap_used`, `expect_used` et `panic` dans tout le code que Pyrite distribue. Ce qui ne peut pas arriver reçoit quand même une réponse, une erreur ou une valeur sans danger.
- **Rattraper ceux des autres.** [`Session::call`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/session.rs) exécute chaque commande dans un `catch_unwind`. Une panique y devient une [`CmdError`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/lib.rs), et la note est remise comme elle était.

Rencontré dans [Une lettre arrive sur le disque](../Visites/Une%20lettre%20arrive%20sur%20le%20disque.md), et à la porte d'[Un clic devient une action](../Visites/Un%20clic%20devient%20une%20action.md).
