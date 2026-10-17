# Fil rouge : la méthode appliquée à un tableur, « SheetCraft »

Un exemple complet, de la phase 0 au premier jalon, pour voir comment chaque principe se
traduit dans un autre domaine que le traitement de texte. Tout ce qui suit est **illustratif**
(SheetCraft n'existe pas) ; la référence est désignée « RefSheet ».

---

## Phase 0 · La fiche de cadrage

```markdown
# Cadrage — SheetCraft

- Référence : RefSheet 16.90 pour macOS (version lue dans « À propos »)
- Promesse au-delà de la parité : recalcul incrémental < 10 ms sur 1 M de cellules ;
  formats ouverts (XLSX, ODS, CSV) ; pilotable par agents (MCP) ; Linux et web
- --app sheetcraft · --name SheetCraft · --target "RefSheet 16.90"
- Publics et flux essentiels :
  - Essentiel : saisir des données ; formules simples (SOMME, MOYENNE) ; mise en forme ;
    trier/filtrer ; ouvrir un XLSX reçu, le modifier, le renvoyer ; imprimer/exporter en PDF
  - Praticien : tableaux croisés, graphiques, formats conditionnels, validation, noms définis
- Dimensions : fonctions, comportement de saisie, interface, formats, moteur de calcul
  (fidélité des résultats), rendu/impression, langues (fonctions localisées !), accessibilité,
  performance, stabilité, plateformes, écosystème (macros), IA
- Formats : XLSX (ECMA-376 SpreadsheetML), ODS (OASIS ODF 1.3), CSV (RFC 4180)
- Décisions du propriétaire : licence (défaut MIT OR Apache-2.0), nom, publication
- Estimation grossière : essentiel 150–250 h, praticien 500–800 h, complet 1 200–2 000 h
```

## Les couches de SheetCraft

| Couche | Crate | Rôle |
|---|---|---|
| L0 | `geom` | unités, références de cellules (`A1`, `$B$2`, `R1C1`) et leur analyse hostile |
| L1 | `model` | classeur → feuilles → cellules (valeur, formule, style) ; primitives d'édition |
| L1 | `numfmt` | formats de nombres (`#,##0.00 €`), dates |
| L2 | `calc` | analyseur de formules, graphe de dépendances, **recalcul incrémental**, bibliothèque de fonctions |
| L2 | `xlsx`, `formats` | SpreadsheetML ; ODS, CSV |
| L2 | `layout` | grille : largeurs, hauteurs, fusion, débordement de texte, sauts de page |
| L3 | `render`, `pdf` | rastériseur de la grille ; export PDF |
| L4 | `engine` | `Session`, sélection de plages, registre, catalogue |
| L5 | `agent` | contrôle, MCP |
| L6 | `ui` | grille, barre de formule, ruban, panneaux |

Chaîne intra-couche déclarée : `calc` peut utiliser `numfmt` (`INTRA_LAYER_ORDER = &[&["numfmt", "calc"]]`).

## Le modèle (doc/04 appliqué)

- Unité d'édition partagée : **le bloc de lignes** (par exemple 64 lignes d'une feuille dans un
  `Arc`), pas la cellule (trop de pointeurs) ni la feuille (trop grosse à copier).
- Position : `CellPos { sheet: usize, row: u32, col: u16 }`, validée contre les limites
  (`MAX_ROWS = 1_048_576`, `MAX_COLS = 16_384`, comme la référence, observées).
- Sélection : ancre + focus + plages supplémentaires (Ctrl+clic).
- Invariants (`validate`) : au moins une feuille, noms de feuilles uniques, formules analysables
  ou marquées en erreur, pas de cycle non signalé.
- Plafonds : nombre de cellules non vides, longueur d'une formule, profondeur d'imbrication des
  parenthèses (récursion de l'analyseur bornée).

## Le catalogue (extrait)

```text
Home|Clipboard|Paste Values|edit.pasteValues
Home|Font|Bold|format.bold
Home|Number|Number Format|format.number
Home|Cells|Insert Rows|sheet.insertRows
Home|Editing|AutoSum|formula.autoSum
Home|Editing|Fill Down|edit.fillDown
Home|Editing|Sort Ascending|data.sortAscending
Insert|Charts|Column Chart|chart.insertColumn
Formulas|Function Library|Insert Function|formula.insertFunction
Formulas|Defined Names|Name Manager|names.manager
Data|Sort & Filter|Filter|data.filter
Review|Changes|Protect Sheet|protect.sheet
View|Window|Freeze Panes|view.freezePanes
```

Inventaire complet de la phase 1 : ~600 lignes. `PARITY_FLOOR = 3.0` au départ (les 20 commandes
du squelette adaptées).

## Des commandes (doc/03 appliqué)

```rust
CommandSpec::new("cell.setValue", "Enter Value", "Formula Bar", set_value)
    .params(r#"{"value": string, "at"?: "A1"}"#)
    .example(r#"{"value": "42", "at": "B2"}"#),
CommandSpec::new("formula.autoSum", "AutoSum", "Home › Editing", auto_sum)
    .key("Alt+=")
    .when(|s| if s.sel.is_single_cell_in_empty_area() { Some("select a cell below or right of numbers") } else { None }),
CommandSpec::new("data.sortAscending", "Sort A to Z", "Home › Editing", sort_asc)
    .params(r#"{"key"?: "B" (column), "header"?: bool}"#)
    .example(r#"{"key": "A"}"#),
CommandSpec::new("calc.inspect", "Inspect Calculation", "Agents", inspect).pure(),
```

`calc.inspect` renvoie, pour une plage, les valeurs calculées, les formules, les dépendances et
les erreurs : un agent vérifie ses formules sans capture d'écran.

## Comportement observé (doc/08, `behavior-parity.md`)

| Entrée | Résultat dans RefSheet | Test |
|---|---|---|
| taper `12` puis Entrée en B2 | B2 = 12 (nombre, aligné à droite), la sélection passe en B3 | `enter_commits_and_moves_down` |
| taper puis Tab, Tab, Entrée | la sélection revient à la colonne de départ, une ligne plus bas | `enter_after_tabs_returns_to_the_starting_column` |
| taper `1/2` en cellule vide | date (1er février de l'année en cours) — **différence volontaire** : nous gardons le texte si la langue n'est pas observée | `slash_input_follows_the_locale` |
| `=SUM(` puis Échap | la cellule garde sa valeur précédente | `escape_cancels_the_edit` |
| Suppr sur une plage | contenus effacés, formats gardés | `delete_clears_contents_but_keeps_formats` |
| Ctrl+Z après une saisie dans 3 cellules | une étape par cellule validée | `each_committed_cell_is_one_undo_step` |

Le moteur de calcul a sa propre doc de parité (`calc-parity.md`) : pour chaque fonction, des
cas observés dans RefSheet (y compris les cas limites : `=ROUND(2.5,0)`, `=1/0`, dates avant
1900) et le test qui les fige. Les **résultats** observés sont des faits ; le code de la
référence n'est évidemment jamais regardé.

## Salle blanche (doc/05 appliqué)

- Les modèles de classeurs de la référence ne sont pas ouverts ; les nôtres sont écrits par nous.
- Les noms de fonctions de formule (`SUM`, `VLOOKUP`) sont des noms de fonctions : permis. Leurs
  textes d'aide : non ; nous écrivons les nôtres.
- Les icônes du ruban sont dessinées en code (Σ pour la somme automatique est un symbole
  mathématique, pas une icône copiée).

## Jalons (extrait de `plan/execution-plan.md`)

| Jalon | Contenu | Tâches |
|---|---|---|
| M0 | squelette, catalogue complet | M0.1–M0.6 |
| M1 | modèle classeur/feuilles/cellules, saisie, sélection de plages, annulation | M1.1 modèle ; M1.2 `cell.setValue` ; M1.3 déplacements Entrée/Tab ; … |
| M2 | moteur de calcul : analyseur, graphe, 50 fonctions courantes, recalcul incrémental | M2.1 analyseur + proptest ; M2.2 graphe et cycles ; M2.3 SUM/AVERAGE/… |
| M3 | XLSX lecture puis écriture, préservation des parties inconnues | |
| M4 | grille, rendu, interface mince, barre de formule | |
| M5 | onglet Accueil complet | |
| … | | |

## Porte alpha

| Flux essentiel | De bout en bout ? |
|---|---|
| Saisir un tableau, des formules simples, le mettre en forme, l'enregistrer, le rouvrir | |
| Ouvrir un XLSX reçu, le modifier, le renvoyer (RefSheet l'ouvre) | |
| Trier et filtrer | |
| Exporter en PDF / imprimer | |

## Une session d'agent type

```text
1. lit AGENTS.md, plan/STATUS.md → « M2.3 : fonctions SUM, AVERAGE, COUNT, MIN, MAX »
2. gh pr list → personne sur calc
3. observe RefSheet : SUM sur texte, cellules vides, booléens, erreurs ; note dans calc-parity.md
4. écrit les tests (calc/tests_functions.rs) → rouges
5. implémente dans crates/calc ; proptest « une formule aléatoire ne panique pas »
6. formula.insertFunction liste les nouvelles fonctions ; capture de la barre de formule regardée
7. gaps.md, calc-parity.md, journal ROADMAP.md, cargo xtask parity, plancher 4.1 → 4.6
8. cargo xtask ci → vert ; commit « M2.3: SUM, AVERAGE, COUNT, MIN, MAX as observed »
9. STATUS.md → « M2.4 : fonctions logiques (IF, AND, OR, NOT) » ; note : « RefSheet traite
   TRUE comme 1 dans SUM d'arguments directs mais pas dans une plage — testé »
```
