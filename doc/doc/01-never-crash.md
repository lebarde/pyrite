# 01 · Ne jamais planter (*never crash*)

> Les gens confient leur travail au logiciel ; un plantage le leur fait perdre. Cette règle
> **passe avant toute fonctionnalité** : on ne livre jamais une fonctionnalité par un chemin
> de panique, et on corrige un plantage avant de construire par-dessus.

## Pourquoi c'est la règle n° 1

Un logiciel de création (texte, image, son, vidéo, données) accumule des heures de travail
dans un état en mémoire. Un plantage efface cet état. L'utilisateur pardonne une fonction
manquante ; il ne pardonne pas la perte de son travail, et il cesse de faire confiance au
logiciel. Avec des agents qui écrivent beaucoup de code vite, la tentation du raccourci
(`unwrap()`, indexation directe) est permanente : la règle doit donc être **mécanique**, pas
morale.

## Les quatre étages de la défense

```text
 1. Le compilateur et clippy refusent les constructions qui paniquent     (prévention)
 2. Les entrées externes sont traitées comme hostiles                       (conception)
 3. Les tests bombardent chaque commande de paramètres absurdes             (preuve)
 4. Session::run attrape une panique échappée et restaure le document       (filet)
```

### 1. Prévention : interdire les paniques à la compilation

En tête de **chaque** crate de production (`lib.rs` ou `main.rs`) :

```rust
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]
```

Et dans `Cargo.toml` du workspace : `unsafe_code = "forbid"`. Les tests, eux, peuvent
paniquer (c'est leur façon d'échouer) : `clippy.toml` contient `allow-unwrap-in-tests = true`,
etc. Voir [`templates/01-workspace.md`](../templates/01-workspace.md).

`clippy::indexing_slicing` va plus loin que WordCraft (qui l'impose par la revue) : il rend
`v[i]` et `s[a..b]` impossibles hors tests. C'est le prix d'une garantie vérifiée par outil ; en
pratique on écrit `v.get(i)`, `s.get(a..b)`, des itérateurs, `split_first`, des motifs
`let [a, b] = slice else { … }`. Attention : `serde_json::Value["clé"]` est aussi signalé ; on
écrit `v.get("clé")`.

Ce qui reste interdit par la revue (aucun lint ne l'attrape entièrement) :

| Construction | Pourquoi elle panique | À la place |
|---|---|---|
| `String::insert_str(i, …)`, `split_off(i)`, `replace_range` | `i` hors frontière de caractère | vérifier `is_char_boundary(i)` avant (le modèle le fait dans `check`) |
| `a - b` sur des entiers non signés | débordement (en debug) | `saturating_sub`, `checked_sub` |
| `x as usize` depuis un `f64` venu de l'extérieur | NaN, négatif, énorme | `p::usize` (filtre fini, ≥ 0, borne) |
| `Vec::with_capacity(n)` avec `n` externe | allocation géante | plafonner `n` par une constante `MAX_*` |
| récursion sur une structure venue d'un fichier | débordement de pile | profondeur maximale explicite |
| `RefCell::borrow_mut`, `Mutex::lock().unwrap()` | double emprunt, empoisonnement | `lock().unwrap_or_else(PoisonError::into_inner)` |
| `panic = "abort"` dans un profil Cargo | désactive le filet n° 4 | ne jamais l'écrire |

### 2. Conception : l'entrée hostile

Tout ce qui vient de l'extérieur du processus est hostile : fichiers ouverts, paramètres de
commande JSON, requêtes du canal de contrôle et de MCP, presse-papiers, variables
d'environnement, noms de fichiers (qui peuvent ne pas être de l'Unicode valide).

Règles de conception :

- **Les positions se valident** avant usage : le modèle expose `check(pos) -> Result` et
  `clamp(pos) -> Pos`. Les commandes valident, la session recadre la sélection après chaque
  commande (`clamp_selection`).
- **Les nombres se bornent** : `geom::clamp_finite`, `geom::parse_length` (refuse NaN,
  infini, négatif, au-delà de `MAX_LENGTH_PT`).
- **Les tailles se plafonnent** par des constantes nommées, vérifiées *avant* d'allouer :
  `MAX_DOC_BYTES`, `MAX_BLOCKS`, `MAX_INPUT_BYTES`, `MAX_MACRO_STEPS`, `MAX_BATCH`, `MAX_LINE`.
- **Les fichiers se valident** après lecture : `Document::validate()` vérifie les invariants
  (au moins un bloc, pas de saut de ligne dans un bloc, tailles). Un fichier qui viole un
  invariant est une erreur lisible, pas un état corrompu en mémoire.
- **Les messages d'erreur tronquent** ce qu'ils citent (`chars().take(40)`) : une entrée
  hostile peut être immense.

### 3. Preuve : le test des paramètres absurdes

Le test le plus important du projet ([`templates/04-crate-engine.md`](../templates/04-crate-engine.md),
`tests.rs`) :

```rust
#[test]
fn hostile_params_never_panic() {
    let junk = [json!(null), json!({}), json!([1, 2, 3]), json!("text"),
        json!({"text": 5, "value": "x", "path": [], "level": -1, "steps": "no"}),
        json!({"anchor": {"block": 9_999_999, "off": 99_999}, "focus": {"block": -1, "off": 1e308}}),
        /* … */];
    for spec in cmd::registry().all() {
        for j in &junk {
            let mut s = session();             // accès fichiers refusé : jamais le disque de l'utilisateur
            let _ = s.run(spec.id, j);
            assert!(s.doc.validate().is_ok(), "{} left an invalid document", spec.id);
        }
    }
}
```

Il parcourt **toutes** les commandes : une commande ajoutée demain est testée sans qu'on écrive
une ligne. Quand un plantage est trouvé ailleurs (rapport d'utilisateur, fuzzing), la charge
utile qui l'a provoqué rejoint la liste `junk`.

Compléments :

- **Tests de propriétés** (`proptest`) sur le modèle et les analyseurs : « n'importe quelle
  suite d'éditions à n'importe quelles positions ne panique pas et laisse un document valide ».
- **Fichiers hostiles** pour chaque lecteur de format : tronqués, vides, géants, mauvais
  encodage, structure valide mais invariants violés.
- **Fuzzing** (`cargo fuzz`, hors CI) sur les lecteurs de formats complexes, une fois qu'ils
  existent ; chaque crash trouvé devient un test de régression.

### 4. Filet : `Session::run` attrape la panique

```rust
let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(self, params)));
let result = caught.unwrap_or_else(|payload| {
    Err(CmdError::Failed(format!("{id}: internal error ({msg}); nothing was changed")))
});
// … puis, sur Err : restauration du document, de la sélection et des piles d'annulation.
```

C'est un **filet de sécurité, pas une licence** : une panique attrapée est un bogue, journalisé
et corrigé avec un test. Le filet garantit seulement que ce bogue coûte un message d'erreur au
lieu d'un document. Le test `a_panicking_command_is_contained` prouve qu'il fonctionne.

Limites du filet, à connaître : il ne protège pas d'une boucle infinie (blocage), d'un
dépassement de pile (abandon du processus), d'un plantage du pilote graphique, ni d'un `abort`.
D'où les étages 1 à 3, et la [récupération](12-persistance-et-recuperation.md) (copies de
secours périodiques) pour ce qui reste.

## Au-delà des paniques : blocages et ressources

- **Pas de travail lourd sur le fil de l'interface** : mise en page incrémentale, rendu à la
  demande, E/S sur un fil de travail ([doc/13](13-performance.md)).
- **Toute boucle sur une donnée externe est bornée** (nombre d'itérations, temps).
- **Toute attente a un délai** (`recv_timeout`, `set_read_timeout`).

## Quand un plantage arrive quand même

Suivre [`process/recette-correction-crash.md`](../process/recette-correction-crash.md) :
reproduire par un test **avant** de corriger, corriger la cause (pas le symptôme), ajouter la
charge utile au test des paramètres absurdes si elle est générique, chercher les autres
occurrences du même motif dans le code.

## Liste de contrôle

- [ ] La crate commence par le bloc `#![deny(...)]`.
- [ ] Aucune constante de taille externe sans plafond nommé.
- [ ] Toute position externe passe par `check` ou `clamp`.
- [ ] `hostile_params_never_panic` passe, et la nouvelle commande a un `example` réaliste.
- [ ] Aucun `panic = "abort"`.
