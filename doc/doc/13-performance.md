# 13 · Performance : des budgets mesurés

> La vitesse est une fonctionnalité, et un argument face au logiciel de référence. Elle se
> **mesure** contre des budgets écrits, sur des documents réalistes, et se protège comme le
> reste.

## Budgets

Écrire des budgets chiffrés tôt, dans `docs/architecture.md` ou une doc de performance :

| Opération | Budget | Mesure |
|---|---|---|
| Frappe d'un caractère dans un document de 200 pages (relayout) | < 5 ms | banc d'essai `perf_probe` |
| Image (frame) d'interface en défilement | < 8 ms (120 Hz) / < 16 ms (60 Hz) | `ui.inspect` → `perf` |
| Ouverture d'un document de 50 Mo | < 2 s | banc d'essai |
| Démarrage jusqu'à la première image | < 500 ms | chronomètre au lancement |
| Annulation d'une étape | < 1 ms | test |

WordCraft affiche dans son README : « typing in a 188-page document re-lays it out in about
1.4 ms » — un chiffre mesuré, daté, reproductible.

## Les techniques qui comptent

1. **Incrémental** : un changement ne recalcule que ce qu'il touche. La mise en page d'un
   paragraphe est mise en cache par **révision** du bloc (un bloc non modifié garde son `Arc`,
   donc son cache) ; seule la suite de la pagination se recalcule, et s'arrête dès qu'elle
   retombe sur l'état précédent.
2. **Paresseux** : on ne rend que les pages visibles ; on ne décode une image qu'à l'affichage.
3. **Partagé** : les instantanés d'annulation partagent les blocs (`Arc`), donc l'annulation ne
   coûte presque rien en temps comme en mémoire.
4. **Hors du fil d'interface** : E/S, encodage, récupération, export sur des fils de travail ;
   l'interface reste fluide pendant un enregistrement.
5. **Mis en cache par page** : le rendu d'une page est une image en cache, invalidée par la
   révision de la page.
6. **Mesuré avant d'optimiser** : un profileur (perf, Instruments, `cargo flamegraph`) sur le
   cas lent réel ; on optimise le cas mesuré, pas le cas imaginé.

## Mesurer

- Un **exemple de banc d'essai** (`crates/ui/examples/perf_probe.rs` ou `cargo bench`) qui
  charge un grand document d'exemple **généré** (pas un fichier réel non redistribuable), joue
  une suite d'actions, et imprime les temps.
- `ui.inspect` renvoie les temps des dernières images : un agent peut mesurer l'application
  en marche.
- Les grands documents réels (thèses, livres) sont un corpus local, comme pour les formats.

## Protéger

- Les budgets critiques deviennent des **tests avec marge** (un test qui échoue si la frappe
  dépasse 20 ms sur la machine de CI, pas 5 : la CI est bruyante) ou un banc d'essai suivi à
  chaque jalon.
- Toute régression de performance mesurée est un bogue, avec son issue.
- Les fuites mémoire comptent : WordCraft a corrigé une croissance mémoire à chaque changement
  de police (la liste des polices chargeait chaque famille qu'elle prévisualisait).

## Liste de contrôle

- [ ] Les budgets sont écrits et datés.
- [ ] Le banc d'essai tourne sur un document généré réaliste.
- [ ] Aucune E/S ni calcul long sur le fil de l'interface.
- [ ] Les caches sont invalidés par révision, pas par heuristique.
