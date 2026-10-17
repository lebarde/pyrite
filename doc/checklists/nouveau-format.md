# Nouveau format de fichier

Doctrine : [doc/01](../doc/01-never-crash.md), [doc/05](../doc/05-clean-room-et-actifs.md), [doc/12](../doc/12-persistance-et-recuperation.md)

- [ ] Spécification publique identifiée et citée (norme, version) ; aucun code GPL/LGPL/AGPL consulté
- [ ] Le lecteur prend des octets, rend un document **validé** ; le moteur seul touche au disque
- [ ] Taille d'entrée plafonnée avant lecture ; décompression plafonnée (zip-bombe) ; récursion bornée
- [ ] Ce qui n'est pas compris est **préservé** (parties opaques réécrites telles quelles), jamais jeté en silence
- [ ] Tests : aller-retour, fichiers hostiles (vide, tronqué, géant, mauvais encodage, incohérent), propriétés
- [ ] Fichiers de test synthétiques (construits dans le test) ; aucun fichier produit par la référence committé
- [ ] Format avec perte signalé (`is_lossy`) et l'utilisateur prévenu
- [ ] `docs/file-format-parity.md` : lecture / écriture / aller-retour / notes ; corpus réel local essayé
- [ ] Ligne du catalogue (ouvrir / enregistrer sous / exporter) et extension reconnue par `Format::from_extension`
