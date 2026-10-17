# Recette : corriger un plantage (ou une perte de données)

Un plantage, un blocage ou une perte de données **passe devant toute fonctionnalité**. On ne
construit pas par-dessus.

## 1. Reproduire par un test, d'abord

- Réduire le cas au minimum : quelle commande, quels paramètres, quel document, quel fichier ?
  Le canal de contrôle et la macro enregistrée (`tools.recordMacro`) donnent souvent la suite
  exacte.
- Écrire le test qui **échoue** (ou panique) avec ce cas. Un fichier hostile se **synthétise**
  dans le test (quelques octets construits) plutôt que de committer le fichier de l'utilisateur.
- Si le test ne reproduit pas, on ne corrige pas « au jugé » : on cherche encore (journal du
  profil, plateforme, version, pilote graphique).

## 2. Trouver la cause, pas le symptôme

| Symptôme | Cause habituelle | Correction de fond |
|---|---|---|
| panique sur un index | position non validée venue d'une entrée | valider à l'entrée (`check`) ou `get()` |
| panique « byte index is not a char boundary » | découpe de chaîne au milieu d'un caractère | frontières de caractères (`is_char_boundary`, itérateurs) |
| débordement | soustraction non signée, multiplication de tailles externes | `saturating_*`, `checked_*` |
| mémoire épuisée | taille annoncée par le fichier crue sur parole | plafond avant allocation |
| pile épuisée | récursion sur une structure du fichier | profondeur maximale |
| blocage | boucle sans borne, attente sans délai, verrou tenu pendant une E/S | borne, `recv_timeout`, E/S hors verrou |
| perte de données | écriture non atomique, échec confondu avec « Annuler », contenu inconnu jeté | écriture atomique, message clair, préservation |
| plantage au lancement | pilote graphique, backend par défaut | repli automatique, variable de choix, journal |

## 3. Corriger, puis généraliser

- Corriger la cause ; le test passe.
- **Chercher les autres occurrences du même motif** dans le code (`grep`), et les corriger dans
  la même PR.
- Si la charge utile est générique (un type inattendu, un nombre absurde), l'**ajouter à la liste
  `junk`** de `hostile_params_never_panic` : toutes les commandes en profitent.
- Si c'est une classe de bogue, envisager un test de structure ou un lint qui l'interdit.

## 4. Prouver et documenter

- `cargo xtask ci` vert.
- Commit : `fix #1440: non-UTF-8 file names no longer crash the CLI` (avec le numéro d'issue).
- Journal de `ROADMAP.md` : ce qui plantait, ce qui se passe maintenant, ce qui reste.
- `docs/gaps.md` (manque « stabilité ») mis à jour si le cas y figurait.
- Répondre à l'issue avec la version qui corrige.

## Les plantages attrapés par le filet

Une panique transformée en erreur par `Session::run` apparaît dans le journal (« internal
error … nothing was changed »). C'est **un bogue**, pas un comportement : même recette.
