# 11 · Une interface mince

> L'interface **lit** l'état de la session et **lance** des commandes. Elle ne contient aucune
> logique métier, ses couleurs viennent de jetons de thème, ses icônes sont dessinées en code,
> et elle est testée sans écran. On pourrait la remplacer sans toucher au moteur.

## Ce que l'interface a le droit de faire

| Oui | Non |
|---|---|
| afficher l'état de la `Session` (document, sélection, état de mise en forme, raison d'indisponibilité) | modifier le document autrement que par `Session::run` |
| traduire une entrée (clic, touche, glisser) en commande + paramètres | contenir une règle métier (« Entrée à la fin d'un titre donne Normal ») |
| ouvrir un dialogue, **puis** lancer la commande avec les valeurs choisies | appeler une commande qui ouvre elle-même un dialogue |
| garder un état purement visuel (onglet ouvert, survol, défilement, animation) | garder une copie de l'état du document qui pourrait diverger |
| définir des commandes `ui.*` (thème, onglet, dialogue, capture) | utiliser une couleur littérale hors du thème |

Si une règle métier apparaît dans l'interface, elle descend dans le moteur (et gagne au
passage un test, l'accès agent et l'annulation).

## Le squelette egui

Template : [`templates/optional/09-ui-egui.md`](../templates/optional/09-ui-egui.md).

- **Barre d'outils = liste d'identifiants** (`TOOLBAR: &[(&str, Icon)]`) : le libellé,
  le raccourci et la disponibilité viennent du registre ; un bouton indisponible est grisé et
  son infobulle donne la raison de `enabled`.
- **Raccourcis** : la touche devient un nom portable (`Mod+Shift+B`), le registre trouve la
  commande (`by_shortcut`). Maj + une touche de curseur étend la sélection.
- **Palette de commandes** (`Mod+Shift+P`) : recherche dans tout le registre. Avec des
  centaines de commandes, c'est l'accès le plus rapide, et il est gratuit.
- **Texte tapé** → `text.insert`.
- **Canal de contrôle de la fenêtre** : les requêtes arrivent par un canal et sont traitées sur
  le fil de l'interface (`App::logic`), avec le même `protocol::handle` que la CLI.

À l'échelle (WordCraft) : ruban à onglets et groupes, *KeyTips* (Alt montre une lettre par
bouton), mini-barre d'outils sur la sélection, menus contextuels, *Backstage* (Fichier), volets,
règles, dialogues — tous construits sur les mêmes identifiants. La personnalisation (ruban,
raccourcis, barre d'accès rapide) est une liste d'identifiants enregistrée dans les préférences.

## Thème : des jetons, pas des couleurs

```rust
pub struct Tokens { canvas, chrome, text, muted, hover, accent, /* … */ }
impl Tokens { pub const LIGHT: Tokens = …; pub const DARK: Tokens = …; }
```

Chaque widget demande `t.text`, `t.hover`… Le thème sombre, le contraste élevé, ou un thème
d'entreprise sont une table de plus. La règle se vérifie facilement par recherche
(`Color32::from_rgb` hors de `theme.rs`) ; un test de structure peut l'imposer.

Le **contenu** (le document) a ses propres couleurs, distinctes de celles de l'interface
(WordCraft : la page reste blanche en mode sombre, sauf option « page sombre » ; le curseur
s'inverse selon ce qu'il recouvre).

## Icônes dessinées en code

Chaque icône : quelques traits dans un carré unité, mis à l'échelle, colorés par le thème.
Aucun fichier, aucune licence, nettes à toutes les échelles. C'est aussi la meilleure garantie
de la règle « aucun actif de la référence » : on ne peut pas copier par accident ce qu'on dessine.

## Ressembler sans copier

L'objectif est que l'utilisateur de la référence **retrouve ses repères** : mêmes
emplacements de fonctions (le champ `location`), mêmes raccourcis, mêmes comportements. Pas les
mêmes pixels : nos icônes, nos couleurs, nos textes. On compare côte à côte avec des captures
(celles de la référence restent locales).

## Accessibilité et internationalisation

- **AccessKit** (activé dans eframe) : chaque contrôle personnalisé déclare son rôle et son
  libellé (`resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label))`).
  Bonus : les tests d'interface trouvent les boutons par libellé (`get_by_label("Bold")`).
- Le canevas du document décrit sa structure (paragraphes, titres, listes, tableaux, curseur)
  aux lecteurs d'écran.
- **Catalogues de traduction** : les libellés des commandes sont des clés ; un catalogue par
  langue ; un test vérifie que chaque catalogue couvre les clés (ou mesure sa couverture) ; la
  langue suit le système par défaut. Les traductions écrites par un agent sont marquées « à
  relire par un locuteur natif ».
- Les écritures de droite à gauche, la saisie par méthode d'entrée (IME), les grandes tailles
  d'interface sont des dimensions de parité à part entière (`localization-parity.md`).

## Tester l'interface

- **egui_kittest** sans fenêtre : construire `App`, trouver un bouton par libellé, cliquer,
  vérifier la session (`clicking_bold_runs_format_bold`).
- **Captures sans écran** pour la revue visuelle et la comparaison avec la référence.
- **Regarder le résultat** à chaque travail d'interface : un agent qui modifie l'interface
  prend une capture et la lit avant de conclure.
- Ne pas piloter une vraie fenêtre au clavier sur une machine partagée (on vole le focus de
  quelqu'un) : passer par le canal de contrôle ou le harnais sans écran.

## Liste de contrôle

- [ ] Toute action de l'interface est un `Session::run(id, …)`.
- [ ] Aucune couleur littérale hors du thème ; aucune image de la référence.
- [ ] Les contrôles personnalisés ont un libellé d'accessibilité.
- [ ] Le travail d'interface a été regardé (capture) et comparé à la référence.
