# Glossaire

| Terme | Définition |
|---|---|
| **Abattement** (*discount*) | Coefficient (< 1) appliqué à un chiffre de préparation pour tenir compte de ce qui empêche encore le travail réel (stabilité, échange de fichiers…), chacun justifié par des preuves. |
| **Actif** (*asset*) | Tout fichier non code : image, icône, police, son, modèle, document d'exemple. Doit être attribué. |
| **Aller-retour** (*round trip*) | Lire un fichier puis le réécrire ; sans perte si le résultat relu est identique. |
| **Arc de travail** | Une portion de travail qui compile et passe la porte : l'unité de commit. |
| **B** (manque bloquant) | Manque qui empêche d'atteindre le stade suivant ; la liste des B définit la bêta. |
| **Boîte noire** | Observation d'un logiciel par ses seules entrées et sorties, sans regarder dedans. |
| **Catalogue** | La liste des fonctions de la référence (`Zone|Groupe|Fonction|id`), comparée au registre pour mesurer la parité. |
| **Commande** | Une action identifiée (`format.bold`) décrite par un `CommandSpec` et exécutée par `Session::run`. |
| **Commande pure** | Commande qui ne modifie pas le document (navigation, requête, export). |
| **Couche** | Niveau d'architecture (L0 à L6) ; une crate ne dépend que des couches inférieures. |
| **Corpus** | Ensemble de fichiers réels de test, local (ignoré par git) quand il n'est pas redistribuable. |
| **Entrée hostile** | Toute donnée venue de l'extérieur du processus, traitée comme potentiellement malveillante ou absurde. |
| **Exemple** (d'une commande) | Paramètres JSON qui doivent réussir sur le document d'exemple ; testé, et documentation pour les agents. |
| **Filet** | Le `catch_unwind` de `Session::run` qui transforme une panique échappée en erreur et restaure le document. |
| **Instantané** (*snapshot*) | Copie de l'état avant une commande ; bon marché grâce au partage par `Arc`. |
| **Journal** (*progress log*) | Table datée de `ROADMAP.md` : ce qui a été livré, écrit pour un utilisateur. |
| **Ligne de statut** | En tête de chaque doc de progression : dernière relecture, dernière mise à jour, nature du changement, version de la référence. |
| **Manque** (*gap*) | Une ligne de `docs/gaps.md` : ce qui manque, preuves, impact, heures, doc. |
| **MCP** | *Model Context Protocol* : protocole par lequel un agent IA appelle les outils d'un logiciel. |
| **Parité** | Degré de ressemblance fonctionnelle et comportementale avec la référence ; mesurée (catalogue) et estimée (profondeur, préparation). |
| **Plancher** (*parity floor*) | Pourcentage minimal de couverture du catalogue, vérifié par un test ; ne fait que monter. |
| **Porte** | Une vérification qui dit oui ou non : `cargo xtask ci` avant commit ; porte alpha avant le stade alpha. |
| **Porte alpha** | Table des flux essentiels d'un utilisateur typique ; tous doivent passer de bout en bout. |
| **Préparation** (*readiness*) | Estimation de la capacité à remplacer la référence pour un public donné. |
| **Préserver** | Conserver tel quel, à l'enregistrement, ce que le modèle ne comprend pas encore d'un fichier. |
| **Profondeur** | Fidélité d'une fonction présente, par opposition à sa simple présence. |
| **Propriétaire** | La personne qui fixe la cible, tranche l'irréversible, relit et fusionne. |
| **Référence** | Le logiciel existant dont on vise la parité (ou, sans lui, le cahier des charges). |
| **Registre** | L'ensemble des commandes, indexé par identifiant. |
| **Salle blanche** (*clean room*) | Développement à partir de l'observation et des spécifications publiques, sans accès au code ni aux actifs de la référence. |
| **Session** | L'état d'édition d'un document : modèle, sélection, annulation, fichier, accès. |
| **Test de comportement** | Test qui fige un comportement observé de la référence, une ligne de doc par test. |
| **Test de structure** | Test qui parcourt tout le registre et vérifie une propriété pour chaque commande. |
| **Tranche verticale** | Un flux complet qui traverse toutes les couches (créer → éditer → enregistrer → rouvrir). |
| **xtask** | Le binaire Rust d'outillage du workspace (`cargo xtask <commande>`). |
