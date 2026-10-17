# 04 · La session : transactions, annulation, modèle partagé

> `Session::run` traite chaque commande comme une **transaction** : soit elle réussit et
> devient une étape d'annulation, soit elle échoue et **rien** n'a changé. Le modèle de
> document est construit pour que ces instantanés coûtent presque rien.

## La session

Une `Session` par document ouvert (une par fenêtre, une par connexion MCP) :

```rust
pub struct Session {
    pub doc: Document,            // le modèle
    pub sel: Selection,           // ancre + focus (le curseur)
    pub path: Option<PathBuf>,    // le fichier d'origine
    pub dirty: bool,              // modifié depuis la dernière sauvegarde native
    pub status: String,           // le dernier message (erreurs comprises) pour la barre d'état
    pub author: String,           // qui modifie (les agents donnent leur nom)
    pub access: FileAccess,       // ce que les commandes peuvent lire et écrire
    history, redo,                // piles d'annulation (Vec<Arc<Snapshot>>)
    typing_open,                  // la frappe en cours se regroupe
    last_command,                 // pour Répéter
    recording,                    // macro en cours d'enregistrement
    depth,                        // profondeur d'imbrication des commandes
    registry: Arc<Registry>,
}
```

Elle grandit avec le projet (état de vue, préférences, cache de mise en page, recherche en
cours…), mais garde un principe : **l'interface lit la session ; seules les commandes la
modifient** (à l'exception de l'état purement visuel, qui peut rester dans l'interface).

## Le déroulé de `Session::run`

Code complet et commenté : [`templates/04-crate-engine.md`](../templates/04-crate-engine.md) (`session.rs`).

```text
1. id inconnu ?                          → Err(Unknown)
2. enabled(&session) renvoie une raison ? → Err(Disabled(raison)), barre d'état mise à jour
3. profondeur > MAX_DEPTH ?              → Err(Failed)
4. si la commande modifie : instantané de retour arrière
      (document, sélection, piles d'annulation, typing_open, dirty)
5. si elle modifie, a un historique, est au niveau 0 et ne prolonge pas la frappe :
      empiler un point de reprise étiqueté par le libellé de la commande
6. exécuter dans catch_unwind
7. Ok  → si le document a changé : dirty, vider redo ; sinon retirer le point de reprise vide
         borner l'historique (UNDO_MAX), mémoriser pour Répéter, enregistrer pour la macro,
         mettre à jour typing_open, recadrer la sélection
   Err → tout restaurer depuis l'instantané, écrire l'erreur dans la barre d'état
```

### Ce qui rend les instantanés bon marché

Le document est une liste de blocs **partagés** : `Vec<Arc<Block>>`. Cloner le document copie
des pointeurs ; modifier un bloc passe par `Arc::make_mut`, qui ne copie **que ce bloc** (et
seulement s'il est partagé, c'est-à-dire s'il appartient aussi à un instantané).

```rust
let snapshot = doc.clone();                  // O(nombre de blocs), pas O(taille du texte)
doc.insert_text(Pos::new(0, 1), "!")?;       // copie le bloc 0 seulement
assert!(Arc::ptr_eq(&doc.blocks[1], &snapshot.blocks[1]));   // le bloc 1 est partagé
```

Les piles d'annulation sont elles-mêmes des `Vec<Arc<Snapshot>>` : les sauvegarder pour le
retour arrière coûte quelques centaines de compteurs incrémentés.

Le même partage permet de **détecter une commande sans effet** sans comparer le texte : si
tous les blocs sont les mêmes pointeurs (`Arc::ptr_eq`), rien n'a changé, et l'étape
d'annulation vide est retirée (`a_command_without_effect_leaves_no_undo_step`).

Pour un modèle plus profond (tableaux dans des cellules, calques dans des groupes, clips dans
des pistes), on applique le même principe **à chaque niveau** : les nœuds sont des `Arc`, une
modification copie le chemin de la racine au nœud modifié (*path copying*), le reste est
partagé. C'est ce que fait WordCraft (« blocks are `Arc`-shared, so snapshots are cheap »).

### La frappe regroupée

Taper « Bonjour » donne une seule étape d'annulation, comme dans tout logiciel d'édition : les
`text.insert` consécutifs se joignent (`typing_open`). Un déplacement du curseur, une sélection
ou n'importe quelle commande modifiante ferme le groupe
(`typing_is_one_undo_step_and_caret_moves_split_it`). Les règles exactes du logiciel de
référence (une sélection puis une frappe font-elles deux étapes ?) s'observent et se figent
dans les tests de comportement.

### Commandes imbriquées et macros

Une commande peut en lancer d'autres (`s.run(...)`). Seul le niveau 0 crée un point de
reprise : une macro de 50 étapes est **une** étape d'annulation, et si l'étape 37 échoue, le
retour arrière du niveau 0 annule les 36 premières. `MAX_DEPTH` borne la récursion (une macro
ne peut pas se lancer elle-même indéfiniment).

### Undo et Redo

Ce sont des commandes comme les autres (`edit.undo`, `edit.redo`), marquées `no_history`
parce qu'elles manipulent elles-mêmes les piles. Leur condition `enabled` renvoie « nothing to
undo » quand la pile est vide : le bouton se grise, l'agent reçoit la raison.

Le test `every_example_runs_and_undo_restores` vérifie, pour **chaque** commande modifiante,
qu'Undo après son exemple restaure exactement le document, et que Redo le réapplique.

## Concevoir le modèle de son domaine

Le squelette fournit un modèle minimal (blocs de texte). Pour le vôtre :

1. **Identifier l'unité d'édition** (paragraphe, cellule, calque, clip) : c'est elle qu'on
   met dans un `Arc`.
2. **Définir les positions** et leur validation (`check`, `clamp`) : bloc + décalage,
   chemin dans un arbre (`[bloc, ligne, cellule, bloc…]`), identifiants stables.
3. **Écrire les primitives d'édition** dans le modèle (L1), toutes en `Result`, toutes
   testées par propriétés : les commandes (L4) les composent.
4. **Écrire les invariants** dans `validate()` et les rétablir dans `ensure_*` après chaque
   commande (« un document a toujours au moins un bloc »).
5. **Sérialiser le modèle complet** (`serde`) : c'est le format natif sans perte, la base de
   la récupération et des tests d'aller-retour.
6. **Préserver ce qu'on ne comprend pas** : un format externe riche contient des parties que
   le modèle ne représente pas encore ; on les garde opaques et on les réécrit telles quelles
   (WordCraft préserve graphiques, SmartArt et OLE avant de savoir les éditer). Perdre en silence
   le contenu d'un utilisateur est un bogue bloquant.

## Liste de contrôle

- [ ] Les nœuds éditables du modèle sont partagés (`Arc`), modifiés par `make_mut`.
- [ ] Les primitives d'édition valident leurs positions et renvoient `Result`.
- [ ] `validate()` décrit les invariants ; les lecteurs de fichiers l'appellent.
- [ ] Les nouvelles commandes ne contournent pas `Session::run` (pas d'appel direct à `run` d'une spec).
- [ ] Undo restaure exactement l'état (test de structure vert).
