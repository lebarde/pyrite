# Nouvelle commande

Doctrine : [doc/03](../doc/03-tout-est-commande.md) · Recette : [process/recette-fonctionnalite.md](../process/recette-fonctionnalite.md)

**Identité**
- [ ] Identifiant `domaine.nomEnCamel`, celui prévu dans le catalogue ; jamais un identifiant publié renommé
- [ ] Libellé (nom de fonction, en nos mots), emplacement dans l'interface
- [ ] Raccourci éventuel, unique (test), variante macOS si la référence en a une

**Contrat**
- [ ] `params` décrit le JSON (optionnels marqués `?`)
- [ ] `example` réussit sur le document d'exemple
- [ ] `.pure()` si elle ne modifie pas le document ; `.no_history()` seulement pour Undo/Redo
- [ ] `enabled` renvoie une raison actionnable quand elle n'a pas de sens

**Implémentation**
- [ ] Tous les paramètres validés (`p::*`), bornés, positions vérifiées
- [ ] Aucun accès disque hors `crate::io` ; aucun dialogue ouvert
- [ ] Résultat JSON utile ; erreurs qui nomment le paramètre et l'attendu
- [ ] Aucune panique possible (pas d'`unwrap`, d'indexation, de découpe hors frontière)

**Preuves**
- [ ] Comportement observé écrit dans la doc de parité, avec le nom du test
- [ ] Test de comportement passant par les commandes
- [ ] Tests de structure verts (paramètres absurdes, exemple + Undo/Redo, échec sans effet)

**Branchement et docs**
- [ ] Bouton / menu / ruban par identifiant ; regardé en capture ; comparé à la référence
- [ ] `document.inspect` permet de vérifier le résultat
- [ ] `gaps.md`, doc de parité, journal `ROADMAP.md`, `parity-checklist.md` régénéré, plancher relevé
