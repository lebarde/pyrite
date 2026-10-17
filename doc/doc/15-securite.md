# 15 · Sécurité

> Un logiciel pilotable est une surface d'attaque. Les fichiers ouverts sont hostiles, le port
> de contrôle est joignable par tout programme local (et peut-être par une page web), et un
> agent peut se tromper de chemin. Chaque entrée a sa défense, en un seul endroit.

## Modèle de menace minimal

| Menace | Exemple | Défense |
|---|---|---|
| **Fichier malveillant** | document qui annonce 4 milliards de blocs, image géante, récursion profonde, zip-bombe | plafonds avant allocation, profondeur bornée, validation des invariants, fuzzing ([doc/01](01-never-crash.md)) |
| **Programme local** sur le port de contrôle | un autre logiciel envoie `file.saveAs` | clé de 256 bits dans un fichier 0600, comparée en temps constant ; écoute sur 127.0.0.1 seulement |
| **Page web** qui vise `127.0.0.1:7981` | requête HTTP forgée par un site | la première ligne non JSON ferme la connexion ; la clé n'est pas devinable ; 30 s pour s'authentifier |
| **Agent qui se trompe** | écrit dans `~/.ssh` ou lit un document privé | racines de lecture et d'écriture (`FileAccess::Confined`), chemins canonisés |
| **Fuite par les journaux** | le texte d'un contrat dans un rapport de bogue | aucun contenu utilisateur dans les journaux ni les messages de panique |
| **Secrets** | clé de signature committée | jamais de secrets dans le dépôt ; décision du propriétaire |
| **Dépendance compromise** | crate malveillante ou vulnérable | dépendances choisies (doc/02), `cargo deny` / `cargo audit`, verrouillage `Cargo.lock` |
| **Mot de passe en clair** | dans une macro enregistrée | les paramètres `password` ne sont jamais enregistrés (macros, Répéter) ni copiés en clair (récupération) |

## Le canal de contrôle en détail

Template : [`templates/05-crate-agent.md`](../templates/05-crate-agent.md) (`control.rs`).

- Liaison sur `Ipv4Addr::LOCALHOST` uniquement.
- Clé : 32 octets de `getrandom`, en hexadécimal ; fichier `<profil>/control-key.local-<port>`
  créé en mode 0600 (Unix), supprimé quand le serveur s'arrête (garde `KeyFile` + `Drop`) ;
  nouvelle clé à chaque lancement.
- Chaque requête porte la clé, ou une requête `auth` par connexion. Clé fausse : réponse
  `unauthorized` et fermeture.
- Ligne > 1 Mio : `line too long` et fermeture. JSON invalide : erreur et fermeture.
- Pas d'authentification dans les 30 s : fermeture.
- Le pont MCP (`mcp --connect`) n'envoie la clé **qu'aux adresses de boucle locale** ; pour
  une machine distante, un tunnel SSH (`ssh -L 7981:127.0.0.1:7981 hôte`).
- `file.close` via le canal refuse de fermer un document non enregistré sans `{"force": true}`
  (une requête ne doit pas pouvoir jeter le travail de l'utilisateur).

## Le confinement des fichiers

- `FileAccess::Unrestricted` pour l'utilisateur (application, CLI) ; `Confined { read, write }`
  pour les agents (`--read-root`, `--write-root`), `deny_all()` pour les tests.
- Vérification **en un seul endroit** (`engine::io`), garantie par le test d'architecture.
- Les fichiers référencés par un fichier ouvert (images d'un HTML) sont lus depuis son dossier,
  donc dans la racine aussi ; un lien qui sort n'est pas suivi.
- Sous Windows : casse ignorée, chemins UNC résolus, noms de périphériques refusés.

## Documents protégés

- Chiffrement selon les spécifications publiques des formats ; mots de passe effacés de la
  mémoire après usage (`zeroize`).
- Pas de copie de secours en clair d'un document chiffré.
- Restrictions d'édition (zones modifiables) vérifiées **dans `Session::run`** : une commande
  qui modifierait une zone protégée échoue et rien ne change.

## Liste de contrôle

- [ ] Toute nouvelle entrée externe a un plafond et une validation.
- [ ] Toute nouvelle méthode du canal de contrôle passe par la clé.
- [ ] Toute nouvelle lecture/écriture de fichier passe par `engine::io`.
- [ ] Aucun secret, aucun contenu utilisateur dans le dépôt, les journaux ou les macros.
