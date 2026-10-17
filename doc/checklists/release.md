# Publication d'une version

Doctrine : [doc/14](../doc/14-multiplateforme-wasm-release.md) · Le **propriétaire** déclenche.

**Avant**
- [ ] `cargo xtask ci` vert sur la branche ; CI verte sur les trois OS
- [ ] Aucune issue ouverte de perte de données ; plantages connus documentés
- [ ] Version mise à jour partout (`cargo xtask version X.Y.Z` si disponible)
- [ ] Notes de version écrites pour les utilisateurs, depuis le journal de `ROADMAP.md`, limites comprises
- [ ] README : téléchargements, dépannage par plateforme, stade

**Construction** (CI sur la branche `release`)
- [ ] Paquets : macOS (signé, notarisé), Windows (signé ; x64, arm64, x86), Linux (AppImage, Flatpak, deb, rpm, tar.gz), web, autres
- [ ] `SHA256SUMS.txt`
- [ ] Secrets de signature fournis par le propriétaire, jamais dans le dépôt

**Après**
- [ ] Installation et lancement vérifiés sur chaque plateforme principale (et le web)
- [ ] Ouverture d'un document, édition, enregistrement, réouverture : vérifiés sur le paquet publié
- [ ] Docs : stade et chiffres de `ROADMAP.md` à jour ; ligne « Releases »
