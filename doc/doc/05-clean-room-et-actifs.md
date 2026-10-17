# 05 · Salle blanche et actifs

> On peut **observer** le logiciel de référence comme le ferait n'importe quel utilisateur. On
> ne lit pas son installation, on ne le désassemble pas, on ne copie ni son code, ni ses textes,
> ni ses images. Chaque actif du projet est original ou sous licence libre, et attribué.

*Ce document décrit une pratique d'ingénierie, pas un avis juridique. Pour un projet commercial
ou à fort enjeu, faites valider la politique par un juriste ; elle reste un point de départ
prudent.*

## Pourquoi c'est vital

Cloner un logiciel existant expose à trois risques : le droit d'auteur (code, textes, images,
modèles), les marques (nom, logo, apparence distinctive) et la contamination par des licences
incompatibles (code GPL copié dans un projet MIT). Une seule icône copiée « temporairement »
peut obliger à réécrire l'historique d'un dépôt public. La règle doit être **absolue** et
**simple**, pour qu'un agent pressé ne l'enfreigne pas.

## Ce qui est permis

| Source | Permis | Comment |
|---|---|---|
| Le logiciel de référence, **utilisé** | ✅ | lancer, cliquer, taper, ouvrir des documents **synthétiques** qu'on a créés, lire le résultat |
| Ses captures d'écran | ✅ local seulement | **sa fenêtre uniquement** (par identifiant de fenêtre, jamais l'écran entier : la machine fait autre chose), rangées dans `plan/observations/` (ignoré par git), jamais committées |
| Sa documentation publique | ✅ | noms de fonctions, raccourcis documentés, comportements décrits ; jamais de copie de texte |
| La **liste** des fichiers de son installation | ✅ | noms et nombre seulement (« 120 outils de correction, 31 dossiers de langue ») ; aucun fichier ouvert |
| Les spécifications publiques des formats | ✅ | normes ISO/ECMA/OASIS, spécifications publiées par l'éditeur |
| Du code sous licence permissive | ✅ | MIT, Apache-2.0, BSD, Zlib, ISC ; MPL-2.0 au plus ; attribution conservée |

## Ce qui est interdit

- Ouvrir, lire, désassembler ou décompiler **quoi que ce soit** dans l'installation de la
  référence (binaires, ressources, modèles, dictionnaires).
- Copier, décalquer, recadrer ou **recréer** une icône, une image, un modèle, un thème, une
  police, un curseur, un son. « Recréer à l'identique » est une copie.
- Copier ses textes au-delà des **noms de fonctions** (pas de messages, pas d'aide, pas de
  libellés longs).
- Committer un fichier **produit** par la référence (un document enregistré par elle peut
  contenir des données, des styles, des métadonnées qui ne sont pas à nous).
- Copier du code GPL/LGPL/AGPL (les autres logiciels libres du domaine), même « pour voir ».
- Embarquer une police propriétaire, même si le document la demande.

## Observer correctement (la méthode boîte noire)

Recette complète : [`process/recette-observation.md`](../process/recette-observation.md).
En résumé :

1. Créer une **entrée synthétique** minimale (un document de trois paragraphes, une feuille
   de quatre cellules).
2. Faire **la même suite d'actions** dans la référence et dans notre logiciel.
3. **Relire le résultat** (structure, texte, positions) plutôt que de comparer des pixels quand
   c'est possible ; pour l'interface, comparer des captures côte à côte.
4. **Écrire ce qu'on a observé** dans la doc de parité (`docs/behavior-parity.md`), avec la
   version de la référence et la date, puis **le figer par un test**.

## Les actifs

### Préférer le code

La meilleure icône est **dessinée en code** : quelques traits dans un carré unité, mis à
l'échelle du bouton, coloriés par le thème ([`templates/optional/09-ui-egui.md`](../templates/optional/09-ui-egui.md),
`icons.rs`). Avantages : aucune question de licence, nettes à toutes les échelles, recolorables
(thème sombre), aucun fichier à attribuer. WordCraft dessine ainsi toute son interface et même
sa bibliothèque d'icônes insérables.

### Sinon : une ligne d'attribution, dans le même commit

`ATTRIBUTION.md` contient une ligne par fichier d'actif : `` `chemin` ``, auteur, source,
licence. `cargo xtask assets` liste les fichiers suivis par git (extensions d'images, polices,
sons, documents, et tout ce qui est sous `assets/`, `docs/images/`, `examples/`) et échoue si
l'un manque. On ajoute la ligne **dans le commit** qui ajoute le fichier.

### Polices

- Ne jamais embarquer une police propriétaire.
- Pour les documents qui en demandent une, utiliser les polices installées sur le système ou
  des **substituts libres métriquement compatibles** (mêmes largeurs de caractères, donc même
  pagination). Une table de substitution vit dans la crate des polices.
- Les fichiers de polices volumineux vont dans un dépôt séparé, entrée facultative du build
  (WordCraft : un dépôt `craft-fonts` et une variable `CRAFT_FONTS_DIR`).

### Contenus par défaut

Documents d'exemple, modèles, thèmes, palettes : **notre** texte et **nos** couleurs
(`sample.rs`). Les images de démonstration sont du domaine public, source notée.

### Marques

Le nom de la référence n'apparaît que pour **décrire la compatibilité** (« compatible avec le
flux de travail de X »), avec une mention de marque en bas du README. Pas de nom, de logo ni de
palette de couleurs qui prête à confusion.

## Liste de contrôle (chaque PR)

- [ ] Aucun fichier issu de la référence ou d'un produit propriétaire.
- [ ] Chaque nouvel actif a sa ligne dans `ATTRIBUTION.md` ; `cargo xtask assets` passe.
- [ ] Les observations sont décrites en mots dans la doc de parité ; les captures restent locales.
- [ ] Aucun code copié d'un projet sous licence incompatible ; nouvelles dépendances permissives.

Voir aussi [`checklists/nouvel-actif.md`](../checklists/nouvel-actif.md).
