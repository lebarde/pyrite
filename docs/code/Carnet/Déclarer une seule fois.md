---
tags: [notion, rust]
english: "[[Declared once]]"
---
Une commande prend des paramètres. Il faut les lire dans du JSON, les vérifier, les décrire aux agents, en faire un formulaire dans la palette, les résumer dans l'aide. Cinq endroits qui disent la même chose sont cinq endroits qui finiront par dire des choses différentes.

Rust a pour cela des *macros* : du code qui écrit du code, avant que le compilateur commence. On les reconnaît à leur `!`. Dans Pyrite, `params!` prend une liste de champs écrite une seule fois :

```rust crates/engine/src/cmd/text.rs
params! {
    pub struct Text {
        /// What to type (it replaces the selection).
        text: String,
        /// Follow the auto-pairing settings, as typing in the window does (default: no; the
        /// text is written as given).
        auto_pair: Option<bool>,
    }
}
```

et [en écrit](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/params.rs) un type, sa lecture et sa description, commentaires compris. `Option` veut dire qu'un champ peut manquer ; un champ qui n'est pas dans la liste est refusé.

La fonction de la commande reçoit alors un `Text`, déjà lu, et non un tas de JSON à fouiller. Si elle demande un champ qui n'existe pas, elle ne compile pas. Et si quelqu'un ajoute un champ, le formulaire, l'aide et les agents le connaissent le jour même.

Le prix à payer : une macro est plus difficile à lire que ce qu'elle écrit. D'où une habitude pour visiter Pyrite : lisez comment une macro est *utilisée*, c'est toujours clair, et n'ouvrez sa définition que s'il le faut.

Vous rencontrerez sa sœur, `choice!`, pour un paramètre qui est un mot parmi quelques-uns, et `json!`, partout, qui permet d'écrire du JSON au milieu de Rust.

Rencontré dans [Un agent demande](../Visites/Un%20agent%20demande.md).
