# 12 · Persistance sûre, récupération et journaux

> Une sauvegarde qui échoue ne doit jamais abîmer le fichier précédent. Un plantage ne doit
> coûter que les dernières secondes de travail. Et quand quelque chose se passe mal chez un
> utilisateur, un journal doit permettre de comprendre — sans jamais contenir son texte.

## Sauvegarde atomique

Template : [`templates/04-crate-engine.md`](../templates/04-crate-engine.md) (`io.rs`, `atomic_write`).

```text
1. créer un fichier temporaire VOISIN, en création exclusive (create_new), nom unique (PID + compteur)
2. y écrire tout le contenu
3. sync_all() : le contenu est sur le disque
4. renommer le temporaire par-dessus la destination (atomique sur un même système de fichiers)
5. en cas d'erreur à n'importe quelle étape : supprimer le temporaire ; l'original est intact
```

Points d'attention (tous rencontrés par WordCraft) :

- **Nom temporaire prévisible = perte de données** : deux sauvegardes concurrentes, ou un
  fichier laissé par un plantage, s'écrasent. Création exclusive + nom unique.
- **Permissions** : un fichier remplacé garde les siennes ; le temporaire reste privé (0600)
  jusqu'à ce qu'elles soient appliquées.
- **Voisin, pas dans `/tmp`** : un renommage entre systèmes de fichiers n'est pas atomique.
- **Windows** : le renommage remplace, mais un antivirus ou un autre programme peut verrouiller
  la destination ; prévoir un message clair et une nouvelle tentative.
- **La synchronisation du dossier** (pour survivre à une coupure de courant) se fait sous Unix
  en ouvrant le dossier et en le synchronisant ; elle n'a pas d'équivalent simple sous Windows :
  écrivez ce que vous garantissez et ce que vous ne garantissez pas.
- **Formats avec perte** : enregistrer en texte brut ne marque pas le document « enregistré »
  par rapport à son fichier natif, et l'interface prévient de la perte (`Format::is_lossy`).
- **Échec de sauvegarde à la fermeture** : le dialogue « enregistrer les modifications ? »
  revient avec la raison ; le document reste ouvert. Ne jamais confondre un échec avec
  « Annuler ».

## Récupération (copies de secours)

Pour ce que le filet anti-panique ne couvre pas (abandon du processus, pilote graphique,
coupure de courant) :

- Un **fil de travail** prend une copie du document (bon marché grâce aux `Arc`) au plus toutes
  les N secondes, **seulement si la révision a changé**, l'encode dans le format natif et
  l'écrit dans `<profil>/recovery/` (même écriture atomique, puis relecture et comparaison).
- **Générations** : la dernière copie valide est gardée tant que la suivante n'est pas validée ;
  la découverte retombe sur une copie plus ancienne si la plus récente est corrompue.
- **Au démarrage**, si des copies existent : proposer de les restaurer (le document restauré
  n'a pas de chemin : « Enregistrer sous » choisit où le garder). La récupération **n'écrit
  jamais** dans le fichier d'origine.
- **Verrous** entre instances (deux fenêtres ne restaurent pas la même copie).
- **Plafonds** (taille par copie, total par profil, nombre de copies).
- **Documents chiffrés** : pas de copie en clair. Tant que la récupération chiffrée n'existe
  pas, elle est désactivée pour eux, et c'est écrit.
- **Désactivable** pour les exécutions d'agents et de tests (`{{APP}}_NO_PREFS`,
  `{{APP}}_PROFILE_DIR` pour un profil isolé). Les sessions sans fenêtre (CLI, MCP) n'en créent
  pas implicitement.
- Documenter le contrat dans `docs/recovery.md` : ce qui est garanti, ce qui peut être perdu
  (« les modifications des dernières secondes avant un plantage »).

## Le profil

Un dossier par utilisateur, selon la plateforme (`control::profile_dir` dans le squelette) :
Linux `$XDG_CONFIG_HOME/{{app}}`, macOS `~/Library/Application Support/{{App}}`, Windows
`%APPDATA%\{{App}}`. Il contient préférences, clés de contrôle, journaux, copies de secours.
`{{APP}}_PROFILE_DIR` le remplace entièrement (exécutions isolées, tests, agents parallèles).

## Journaux

- **Où** : sur la sortie d'erreur **et** dans `<profil>/logs/{{app}}.log` — une application
  lancée depuis le Dock ou un menu n'a pas de terminal, et c'est ce fichier qu'on joint à un
  rapport de bogue.
- **Rotation** : chaque lancement décale le journal précédent (`.1.log`, `.2.log`), pour que le
  journal d'une exécution qui a planté survive au redémarrage ; taille plafonnée (16 Mio).
- **Niveaux** : les crates du projet en `info`, le reste en `warn` ; `RUST_LOG` remplace (syntaxe
  env_logger).
- **Contenu** : les parties illisibles d'un fichier, ce qu'un export a dû laisser de côté, les
  paniques que le filet a attrapées, les choix de rendu graphique. **Jamais le texte du
  document**, et un message de panique ne cite pas le texte qu'il contient.
- **Crochet de panique** : installer un `panic::set_hook` qui écrit la panique (emplacement,
  message tronqué, version) dans le journal avant que le filet ne la transforme en erreur.

## Liste de contrôle

- [ ] Toute écriture de fichier utilisateur passe par l'écriture atomique.
- [ ] Un échec de sauvegarde laisse l'original intact et le document ouvert, avec la raison.
- [ ] La récupération (application de bureau) est en place avant la bêta, avec son contrat écrit.
- [ ] Les journaux ne contiennent aucun contenu utilisateur.
