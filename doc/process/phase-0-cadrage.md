# Phase 0 · Cadrage

**But :** savoir *quoi* construire, *contre quoi* se mesurer, et ce qui revient au propriétaire,
avant d'écrire une ligne de code.
**Durée typique :** 1 à 3 jours (dont une bonne part d'observation de la référence).
**Porte de sortie :** la fiche de cadrage ci-dessous est remplie et validée par le propriétaire.

## Étapes

### 1. Nommer la cible

- Le **logiciel de référence**, sa **version exacte**, la plateforme d'observation, comment la
  version a été lue. (« Reference Spreadsheet 16.113.4 pour macOS, version lue dans les
  informations du paquet. ») Toutes les mesures de parité citeront cette version.
- Ou, sans référence : le **cahier des charges** (voir [doc/06](../doc/06-parite-mesuree.md#sans-logiciel-de-référence)).
- La **promesse au-delà de la parité** : vitesse, ouverture des formats, pilotage par agents,
  plateformes supplémentaires (Linux, web), confidentialité (tout hors ligne)…

### 2. Définir les publics et leurs flux essentiels

Trois publics, comme dans la mesure de préparation :

| Public | Qui | Ses flux essentiels (5 à 8) |
|---|---|---|
| Essentiel | utilise 10 % des fonctions, tous les jours | ex. créer, mettre en forme, enregistrer, ouvrir un fichier reçu, imprimer/exporter |
| Praticien courant | travail hebdomadaire complet | + fonctions avancées du métier |
| Cible complète | tout ce que fait la référence | tout |

Les flux essentiels deviennent **la porte alpha** (table de `docs/roadmap.md`).

### 3. Faire l'inventaire de la référence (première passe)

En salle blanche ([recette-observation.md](recette-observation.md)) :

- Les **menus, rubans, barres d'outils, menus contextuels** : une liste brute de toutes les
  fonctions, par zone et groupe. Ce sera le catalogue (`catalog.rs`) en phase 1.
- Les **formats** lus et écrits, et leurs spécifications publiques.
- Les **dimensions** de parité propres au domaine : interface, comportement de saisie, formats,
  mise en page/rendu, matériel (impression, stylet, scanner…), langues (interface et contenu),
  accessibilité, écosystème (macros, extensions, nuage), IA.
- La **liste des fichiers** de l'installation, pour mesurer l'ampleur (nombre de langues, de
  dictionnaires, de modèles) — noms seulement.

### 4. Choisir les techniques structurantes

| Question | Défaut Forge | Décider si… |
|---|---|---|
| Langage | Rust stable, édition 2024 | — |
| Interface | egui (immédiat, natif + web, rapide à itérer) | besoin d'un rendu très spécifique (alors une couche L6 à soi) |
| Rendu / export | rastériseur CPU pur Rust ; export PDF pur Rust | le domaine demande le GPU (image, vidéo) |
| Formats | lecteurs/écrivains écrits d'après les spécifications | une crate permissive solide existe |
| Plateformes | macOS, Windows, Linux, web | BSD, mobile |
| Licence | MIT OR Apache-2.0 | **décision du propriétaire** |

### 5. Lister les décisions du propriétaire

Écrites dans `plan/execution-plan.md` § Questions for the owner, avec un défaut réversible
pour avancer : licence, nom et marque, dépôt et visibilité, signature des paquets, services en
ligne, télémétrie (défaut : aucune), dépendances non Rust, polices substituts à financer.

### 6. Estimer grossièrement

Ordre de grandeur en heures d'agent par dimension (fourchettes larges), pour décider du
périmètre de la première version. WordCraft : ~650–1 100 h pour la cible complète d'un
traitement de texte, ~90–140 h pour le public essentiel une fois l'alpha atteinte. On
recalibrera sur l'historique réel dès la phase 2.

## La fiche de cadrage (à remplir)

```markdown
# Cadrage — <Nom>

- Référence : <logiciel> <version exacte> sur <plateforme> (version lue : <comment>)
- Promesse au-delà de la parité : <3 points>
- Préfixe des crates (--app) : <nom> · Nom affiché : <Nom>
- Publics et flux essentiels :
  - Essentiel : <flux 1>, <flux 2>, …
  - Praticien : …
- Dimensions de parité retenues : fonctions, comportement, interface, formats, <rendu>, <matériel>, langues, accessibilité, performance, stabilité, plateformes, écosystème, IA
- Formats : <format> (spec : <référence publique>), …
- Plateformes : macOS, Windows, Linux, web (+ …)
- Techniques : interface <egui>, rendu <…>, export <…>
- Décisions du propriétaire (et défauts provisoires) : licence <MIT OR Apache-2.0>, …
- Estimation grossière : essentiel <x–y h>, praticien <…>, complet <…>
- Validé par le propriétaire le <date>
```

## Pièges

- **Viser trop petit** : un catalogue partiel donne un pourcentage flatteur et faux. Inventoriez
  tout, même ce que vous ne ferez pas avant longtemps.
- **Oublier les dimensions invisibles** : localisation, accessibilité, matériel, impression,
  corpus de fichiers réels. WordCraft a dû réviser une estimation qui les avait omises.
- **Copier en observant** : la fiche contient des noms de fonctions et des observations en nos
  mots, rien d'autre.
