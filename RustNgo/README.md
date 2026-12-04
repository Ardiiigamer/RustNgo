# RustNgo

**Le navigateur léger qui fait le ménage.** RustNgo est un navigateur gratuit et open source pour Windows, écrit en Rust. Il bloque les pubs et les pisteurs, passe un onglet en navigation privée d'un raccourci, nettoie le PC et prévient quand un site montre des signes de faille.

Site : <https://ardiiigamer.github.io/RustNgo/> · Téléchargement : [dernière version](https://github.com/Ardiiigamer/RustNgo/releases/latest/download/RustNgo-windows-x64.zip)

*English: RustNgo is a lightweight, open-source Windows browser written in Rust on top of Microsoft Edge WebView2, with a built-in ad and tracker blocker, same-tab private browsing, a PC cleaner and passive website security warnings. The interface is in French.*

## Fonctions

- **Bloqueur de pubs et de pisteurs** : moteur [adblock-rust](https://github.com/brave/adblock-rust) avec les listes EasyList, EasyPrivacy, Liste FR et uBlock, plus un filtre réseau local qui coupe les régies avant la connexion. Désactivable site par site.
- **Fenêtres surgissantes bloquées**, y compris dans les lecteurs vidéo intégrés.
- **Navigation privée dans le même onglet** (`Ctrl+Maj+N`).
- **Téléchargements** : suppression automatique des fichiers récupérés en privé, nettoyage des anciens vers la corbeille.
- **Nettoyage et optimisation du PC** : fichiers temporaires, caches, programmes au démarrage, mode d'alimentation, point de restauration.
- **Sécurité des sites (analyse passive)** : alerte en cas d'erreur de base de données affichée, de mot de passe demandé sans chiffrement, de bibliothèques avec failles connues (CVE) ou de logiciel serveur en fin de vie. Aucun test n'est envoyé aux sites.
- **Favoris et import** depuis Chrome, Edge, Brave ou Vivaldi.
- **Page Nouvel onglet** avec favoris et sites les plus visités, **plein écran** (`F11`).
- **Navigateur par défaut** : un bouton dans les Réglages inscrit RustNgo auprès de Windows ; les liens cliqués dans les autres applications s'ouvrent dans un nouvel onglet.
- **Assistant Claude (optionnel, désactivé par défaut)** : accès local uniquement (canal nommé Windows + jeton aléatoire), confirmation à chaque action, onglets privés et sites sensibles exclus.

## Installer

1. Téléchargez [`RustNgo-windows-x64.zip`](https://github.com/Ardiiigamer/RustNgo/releases/latest/download/RustNgo-windows-x64.zip).
2. Extrayez le dossier (clic droit > « Extraire tout ») sur votre disque.
3. Lancez `RustNgo.exe`. Le programme n'étant pas encore signé, Windows peut afficher « Windows a protégé votre ordinateur » : « Informations complémentaires » puis « Exécuter quand même ».

Configuration requise : Windows 10 ou 11 (64 bits) avec le [runtime WebView2](https://developer.microsoft.com/microsoft-edge/webview2/), déjà présent sur la plupart des PC.

Chaque version publiée est accompagnée de son empreinte SHA-256 (`.sha256`) pour vérifier le téléchargement.

## Raccourcis

| Raccourci | Action |
|---|---|
| `Ctrl+T` / `Ctrl+W` | Nouvel onglet / fermer l'onglet |
| `Ctrl+Maj+T` | Rouvrir l'onglet fermé |
| `Ctrl+Maj+N` | Passer l'onglet en navigation privée (et revenir) |
| `Ctrl+L` ou `F6` | Barre d'adresse |
| `Ctrl+D` / `Ctrl+Maj+O` | Ajouter aux favoris / panneau des favoris |
| `Ctrl+H` / `Ctrl+J` | Historique / téléchargements |
| `F11` / `Échap` | Plein écran / en sortir |
| `F12` | Outils de développement |

## Données et vie privée

- Réglages, historique, favoris et téléchargements : `%APPDATA%\RustNgo`. Cache et listes de filtres : `%LOCALAPPDATA%\RustNgo`.
- RustNgo n'envoie aucune statistique d'utilisation. Il télécharge seulement les listes de filtres depuis leurs sites officiels. Le moteur WebView2 suit les paramètres de diagnostic de Windows.
- Pour désinstaller : supprimez le dossier du programme et les deux dossiers ci-dessus.

## Compiler

RustNgo se compile depuis Linux (ou WSL) vers Windows avec mingw-w64 :

```sh
sudo apt install mingw-w64            # Debian / Ubuntu
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
cargo test --lib                       # tests (multiplateformes)
```

Les fichiers produits sont dans `target/x86_64-pc-windows-gnu/release/`. Copiez `WebView2Loader.dll` (dans `target/.../build/webview2-com-sys-*/out/x64/`) à côté de `RustNgo.exe`.

Publier une version : sur la page « Releases », créez une version avec une étiquette `vX.Y.Z`. Le workflow [`release.yml`](.github/workflows/release.yml) compile, teste et y joint le `.zip`.

### Organisation du code

| Dossier | Contenu |
|---|---|
| `src/filters.rs`, `assets/` | Moteur de blocage, règles intégrées, scripts anti-pop-up et anti-pub |
| `src/security.rs`, `assets/security.js` | Analyse passive de la sécurité des sites |
| `src/store.rs`, `src/import.rs` | Réglages, historique, favoris, import Chrome / Edge |
| `src/cleaner.rs` | Nettoyage du PC |
| `src/mcp.rs`, `src/bin/rustngo-mcp.rs` | Serveur MCP local pour l'assistant Claude |
| `src/app/` | Fenêtre, onglets, WebView2, filtre réseau local (Windows) |
| `ui/` | Barre d'outils, panneaux, page Nouvel onglet (HTML) |
| `docs/` | Site web (GitHub Pages) |

## Feuille de route

- Version Linux (WebKitGTK)
- Version Android
- Mode compact et écran partagé
- Outil de recherche de vols sur plusieurs aéroports

## Contribuer

Les signalements et propositions sont bienvenus dans les [issues](https://github.com/Ardiiigamer/RustNgo/issues). Pour une faille de sécurité dans RustNgo, utilisez plutôt un [signalement privé](https://github.com/Ardiiigamer/RustNgo/security/advisories/new).

## Licence

RustNgo est distribué sous [licence MIT](LICENSE).

Composants tiers : [wry](https://github.com/tauri-apps/wry) et [tao](https://github.com/tauri-apps/tao) (MIT / Apache-2.0), [webview2-com](https://github.com/wravery/webview2-rs) (MIT), [adblock-rust](https://github.com/brave/adblock-rust) (MPL-2.0), [rusqlite](https://github.com/rusqlite/rusqlite) (MIT) et SQLite (domaine public), [serde](https://serde.rs) (MIT / Apache-2.0). Les listes de filtres (EasyList, EasyPrivacy, Liste FR, uBlock) ne sont pas incluses dans le dépôt : elles sont téléchargées depuis leurs sources et restent soumises à leurs propres licences.
