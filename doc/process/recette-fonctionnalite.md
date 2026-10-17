# Recette : livrer une fonctionnalité

La boucle de base, répétée des centaines de fois. Elle prend une fonction du catalogue (ou un
manque de `docs/gaps.md`) et la livre **entièrement** : observée, testée, implémentée,
branchée, documentée, mesurée.

```text
 0. choisir    1. observer    2. tester      3. implémenter    4. brancher     5. documenter   6. porte     7. commit
 ─────────     ──────────     ──────────     ─────────────     ──────────      ───────────     ────────     ────────
 STATUS.md     la référence   le test de     la commande       l'interface     gaps, parité,   cargo        Mx.n: …
 gaps.md       (boîte noire)  comportement   (+ primitives)    (bouton,        journal,        xtask ci     STATUS.md
 PR ouvertes   → doc parité   qui échoue     → test vert       raccourci)      parity
```

## 0. Choisir

- La prochaine tâche de `plan/STATUS.md`, ou le manque non bloqué le plus haut de `docs/gaps.md`.
- `gh pr list` : personne n'y travaille déjà ? Sinon, prendre autre chose.
- Lire la ligne du catalogue : l'**identifiant** de la commande est déjà choisi.

## 1. Observer

[recette-observation.md](recette-observation.md). Sortie : des lignes dans la doc de parité du
domaine (`docs/behavior-parity.md` pour le comportement), en nos mots :

```markdown
| Enter on an empty nested list item | moves it up one level; only a top-level empty item leaves the list | `enter_on_an_empty_nested_item_moves_it_up_a_level_first` |
```

Le nom du test est écrit **avant** le test.

## 2. Tester d'abord

Dans `tests_behavior.rs` (comportement) ou à côté du module (logique) : le test, qui passe par
les **commandes** (`s.run("text.enter", …)`), comme le clavier. Il échoue (la commande n'existe
pas ou se comporte mal).

## 3. Implémenter

1. Si le modèle manque d'une primitive, l'ajouter en L1 (en `Result`, avec un test de propriété
   si elle prend des positions).
2. La commande dans `crates/engine/src/cmd/<domaine>.rs` :

```rust
CommandSpec::new("format.italic", "Italic", "Home › Font", italic)
    .key("Mod+I")
    .params(r#"{"value"?: bool (default: toggle)}"#)
    .example(r#"{"value": true}"#),
```

3. `run` valide tous les paramètres (`p::*`), ne touche pas au disque, renvoie un résultat
   utile, et une erreur actionnable sinon.
4. `enabled` si la commande n'a de sens que dans certains états, avec une raison lisible.
5. Le test passe ; **les tests de structure aussi** (l'exemple doit marcher sur le document
   d'exemple, Undo doit restaurer).

## 4. Brancher

- Interface : un identifiant ajouté à la barre d'outils / au ruban / au menu ; le raccourci est
  déjà dans la spec ; un dialogue éventuel collecte les valeurs puis lance la commande.
- Regarder le résultat (capture sans écran) et comparer avec la référence.
- Si la fonctionnalité doit être vérifiable par un agent, `document.inspect` expose l'état
  nécessaire.
- Les libellés nouveaux entrent dans les catalogues de traduction (marqués à relire).

## 5. Documenter

Dans le **même** commit :

- `docs/gaps.md` : la ligne fermée, réduite (« … landed; still missing: … ») ou supprimée ;
- la doc de parité du domaine : ✅/🟡 et preuve ;
- `ROADMAP.md` : une ligne datée dans le journal, écrite pour un utilisateur, avec les limites ;
- la ligne de statut et l'historique de chaque doc touché ;
- `cargo xtask parity` (le fichier généré change) ; relever `PARITY_FLOOR` si le chiffre a monté ;
- `docs/control-protocol.md` / `docs/mcp.md` si l'interface agent change.

## 6. Porte

`cargo xtask ci`. Rouge : corriger, pas contourner.

## 7. Commit et suite

```sh
git add -A
git commit -m "M2.4: italic (Mod+I), with behaviour tests"
```

Mettre à jour `plan/STATUS.md` (fait, prochaine tâche, notes). Enchaîner.

## Variantes

| Cas | Différence |
|---|---|
| **Format de fichier** | l'« observation » est la spécification publique + des fichiers synthétiques ; tests d'aller-retour et fichiers hostiles ; préserver l'inconnu |
| **Mise en page / rendu** | captures et comparaison (SSIM) avec la référence, budgets de performance |
| **Dialogue** | le dialogue est une vue sur des commandes existantes ; tester les commandes, regarder le dialogue |
| **Langue** | catalogue de traduction ; ce qu'un agent écrit est marqué « à relire par un locuteur natif » |
| **Comportement volontairement différent** | ligne dans « Known differences » avec la raison |

Liste de contrôle : [`../checklists/nouvelle-commande.md`](../checklists/nouvelle-commande.md).
