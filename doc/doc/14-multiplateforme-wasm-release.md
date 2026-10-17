# 14 · Multiplateforme, web et publication

> Un seul code Rust pour macOS, Windows, Linux (et BSD) en natif, et pour le navigateur en
> WebAssembly. Le web ne se casse jamais : `cargo xtask wasm` le vérifie à chaque commit.

## Le web (wasm) comme garde-fou d'architecture

Faire compiler L0–L4 et l'interface pour `wasm32-unknown-unknown` impose de bonnes pratiques :
pas d'accès direct au disque (tout passe par `engine::io`), pas de fils système dans le moteur,
pas de dépendance C, pas d'horloge système implicite. Une crate qui casse le build web a
généralement un problème de couche.

Ce qui varie selon la plateforme, et où le mettre :

| Besoin | Natif | Web | Où |
|---|---|---|---|
| ouvrir / enregistrer | chemins, `std::fs` | sélecteur de fichiers du navigateur, téléchargements | app (et `io` derrière une abstraction) |
| presse-papiers | `arboard` | API du navigateur | interface |
| fils de travail | `std::thread` | aucun (ou workers) | derrière une abstraction, avec repli synchrone |
| aléatoire | `getrandom` | `getrandom` avec la fonction `wasm_js` | L5 (le canal de contrôle n'existe pas sur le web) |
| impression | API système | impression du navigateur | app |
| préférences | profil | `localStorage` | app |

Le binaire web (`apps/{{app}}-web`) utilise le lanceur web d'eframe (WebGPU avec repli WebGL2)
et se sert avec `trunk serve`. **Rust uniquement** : pas de JavaScript/TypeScript écrit à la
main ; ce que `wasm-bindgen` génère suffit.

## Les écueils par plateforme (constatés)

- **Windows** : pilotes graphiques qui plantent à l'initialisation d'un backend (laisser
  choisir par une variable d'environnement, `WGPU_BACKEND`, et choisir prudemment par défaut) ;
  compilateur de shaders absent ; Windows 32 bits sans DirectX 12 ; renommage bloqué par
  l'antivirus ; noms de périphériques (`CON`, `NUL`) dans les chemins.
- **macOS** : signature et notarisation obligatoires pour une distribution sans alerte ;
  raccourcis spécifiques (⌘, ⌥ pour les mots) ; ouverture par double-clic (événements Apple).
- **Linux** : Wayland ou X11 (le glisser-déposer de fichiers n'existe qu'en X11 dans winit :
  passer par XWayland par défaut, Wayland natif en option) ; mise à l'échelle fractionnaire ;
  Flatpak (bac à sable, identifiant d'instance pour les fichiers de clé).
- **Partout** : noms de fichiers non Unicode (`OsString` jusqu'au bout) ; écrans plus petits que
  la fenêtre enregistrée (la réduire à l'ouverture) ; échelle d'affichage mal rapportée.

Chaque écueil trouvé devient : un correctif, un test si possible, une ligne dans le README
(section « si l'application ne s'ouvre pas ») et une option de diagnostic documentée.

## Publication

- Une **branche `release`** déclenche la construction de tous les paquets en CI.
- Paquets typiques : macOS DMG universel signé et notarisé ; Windows MSI et zip portable (x64,
  arm64, x86) signés ; Linux AppImage (avec mise à jour delta `.zsync`), Flatpak, deb, rpm,
  tar.gz (x86_64, aarch64) ; FreeBSD ; site web statique zippé ; `SHA256SUMS.txt`.
- **Signature** : les certificats et clés sont des **secrets du propriétaire** (jamais dans le
  dépôt, jamais manipulés par un agent sans accord explicite).
- **Version** : `cargo xtask version X.Y.Z` met à jour la version partout ; le journal de
  `ROADMAP.md` et les notes de version disent ce qui a changé pour l'utilisateur.
- Les scripts d'empaquetage (`packaging/<os>/`) sont vérifiés (`shellcheck`) en CI quand ils
  changent.
- Les paquets communautaires (AUR, overlays) sont listés dans le README comme maintenus par
  d'autres.

## Liste de contrôle (avant une publication)

Voir [`checklists/release.md`](../checklists/release.md).
