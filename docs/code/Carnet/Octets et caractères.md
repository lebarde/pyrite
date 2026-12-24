---
tags: [notion, rust]
english: "[[Bytes and characters]]"
---
Quelle est la longueur de `été` ? Trois caractères pour vous, cinq octets pour l'ordinateur : Rust garde le texte en UTF-8, où `é` prend deux octets. Une place dans un texte est donc un nombre d'**octets** depuis son début, car on y va alors tout droit, tandis que compter les caractères oblige à relire tout ce qui précède.

Le prix à payer : certains nombres ne sont pas des places. L'octet 1 de `été` tombe au milieu de la première lettre, et couper là ferait planter le programme. Pyrite ne coupe donc jamais sans demander :

```rust
let text = "été";
assert_eq!(text.get(0..2), Some("é"));
assert_eq!(text.get(0..1), None);
```

`get` répond `None` là où la coupe directe, `&text[0..1]`, planterait. La coupe directe est interdite dans tout le code que Pyrite distribue, par la règle `indexing_slicing` du vérificateur : un nombre faux doit donner au pire une réponse fausse, jamais une note perdue.

Dans Pyrite, une place dans une note est une [`Pos`](https://github.com/lebarde/pyrite/blob/main/crates/model/src/lib.rs) : la ligne, puis l'octet dans cette ligne. `Document::check` dit si elle existe vraiment. Comme chaque ligne compte depuis son propre début, taper dans l'une ne déplace jamais une place dans une autre.

Rencontré dans [Un clic devient une action](../Visites/Un%20clic%20devient%20une%20action.md) et [Une lettre arrive sur le disque](../Visites/Une%20lettre%20arrive%20sur%20le%20disque.md).
