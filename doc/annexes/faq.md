# Questions fréquentes

**Mon projet n'imite aucun logiciel existant. La méthode s'applique-t-elle ?**
Oui. Le catalogue devient le cahier des charges, les docs de parité deviennent des docs de
conformité, les tests de comportement figent vos décisions de conception au lieu
d'observations. Tout le reste (commandes, couches, transactions, porte, docs) est identique.
Voir [doc/06](../doc/06-parite-mesuree.md#sans-logiciel-de-référence).

**Mon projet n'est pas un éditeur de documents (un jeu, un serveur, un outil en ligne de
commande).**
Les principes « ne jamais planter », « couches vérifiées », « une seule porte », « docs
honnêtes », « salle blanche » valent partout. « Tout est une commande » et la session
transactionnelle sont faits pour les applications où l'utilisateur modifie un état
(éditeurs, outils de création, outils métier) ; un serveur aura plutôt des requêtes, avec les
mêmes règles (identifiants stables, paramètres validés, transaction par requête).

**`clippy::indexing_slicing` est pénible.**
C'est le prix d'une garantie vérifiée. Les itérateurs, `get`, `split_first`, les motifs de
tranches (`let [a, b] = s else {…}`) couvrent presque tout. Pour une boucle de calcul intensif
où l'indice est prouvé valide, un `#[allow(clippy::indexing_slicing)]` local **avec un
commentaire qui donne la preuve** est acceptable ; il se voit en revue.

**Pourquoi des `&'static str` dans `CommandSpec` et pas des types générés ?**
Simplicité, compilation rapide, registre lisible et sérialisable pour les agents. Les
paramètres en `serde_json::Value` sont validés à l'entrée de chaque commande ; si une commande
a beaucoup de paramètres, elle peut les désérialiser dans une structure `#[derive(Deserialize)]`
et convertir l'erreur en `CmdError::Params`.

**Le clonage du document à chaque commande ne coûte-t-il pas cher ?**
Non, parce que le document est fait de nœuds partagés (`Arc`) : un clone copie des pointeurs.
Si votre modèle a des millions de nœuds au même niveau, regroupez-les (blocs de 64 lignes dans
un tableur) ou passez à une structure persistante (arbre) ; la règle reste « un instantané
coûte O(nœuds modifiés) ».

**egui est-il obligatoire ?**
Non. L'interface est la couche L6, remplaçable. egui est le défaut parce qu'il est en Rust,
natif et web, immédiat (l'interface relit l'état à chaque image, ce qui colle au modèle
« l'interface lit la session »), et testable sans écran avec egui_kittest.

**Comment gérer une fonctionnalité énorme (un moteur de mise en page, de calcul) ?**
Une crate à part dans sa couche, sa propre doc de parité, ses propres tests de propriétés, des
budgets de performance, et des tâches de jalon découpées en sessions. Les commandes qui
l'utilisent restent minces.

**Faut-il vraiment remplir tout le catalogue dès le début ?**
Oui : sinon le pourcentage mesure ce que vous avez déjà fait. Un catalogue complet à 3 % est
plus utile qu'un catalogue partiel à 80 %.

**Que faire si `cargo xtask ci` est trop lent ?**
Mesurer quelle étape coûte (souvent clippy et les tests). Pistes : `profile.dev.package."*"`
optimisé (déjà dans le template), un `CARGO_TARGET_DIR` par agent, `sccache`, déplacer les
bancs d'essai et le corpus hors de `ci` (mais dans une routine régulière). Ne jamais retirer
une vérification de la CI.

**Puis-je regarder le code d'un logiciel libre concurrent ?**
Sous licence permissive (MIT, Apache, BSD) : oui, en respectant la licence et l'attribution.
Sous GPL/LGPL/AGPL : non, ni pour s'en inspirer de près ; la salle blanche s'applique.

**Comment un agent sait-il qu'il a fini ?**
[process/definition-of-done.md](../process/definition-of-done.md), et une porte verte.

**Les traductions écrites par un agent sont-elles acceptables ?**
Comme point de départ, oui, marquées « à relire par un locuteur natif » dans la doc de
localisation ; la relecture native est un manque à part entière.
