<p align="center">
  <img src="docs/icon-256.png" width="128" height="128" alt="Icône de RustNgo : deux chevrons blancs sur un carré arrondi bleu-violet">
</p>

<h1 align="center">RustNgo</h1>

**Le navigateur léger qui fait le ménage.** RustNgo est un navigateur gratuit et open source pour Windows, Linux et Android, écrit en Rust. Il bloque les pubs et les pisteurs, traduit les scans (manhwa, manga, manhua) et les sous-titres en français, passe un onglet en navigation privée d'un raccourci, nettoie le PC et prévient quand un site montre des signes de faille.

Site : <https://ardiiigamer.github.io/RustNgo/> · Téléchargement : [Windows](https://github.com/Ardiiigamer/RustNgo/releases/latest/download/RustNgo-windows-x64.zip) · [Linux](https://github.com/Ardiiigamer/RustNgo/releases/latest/download/RustNgo-linux-x86_64.tar.gz) · [Android](https://github.com/Ardiiigamer/RustNgo/releases/latest/download/RustNgo-android.apk)

*[English version](README.md) · [中文简介](README.md#中文简介)*

L'interface est en français, en anglais et en chinois : RustNgo suit la langue du système (Paramètres > Langue et traduction pour la changer).

<p align="center">
  <img src="docs/screenshots/scan-translation-fr.png" width="760" alt="Une page de BD coréenne en deux cases, à côté de la même page dont les trois bulles sont traduites en français par RustNgo">
</p>

## Captures d'écran

| | |
|---|---|
| <img src="docs/screenshots/scan-browser-fr.png" alt="RustNgo affiche un chapitre de BD dont les bulles sont traduites en français, avec le panneau de traduction des scans"> | <img src="docs/screenshots/blocker-fr.png" alt="Un article de presse sans ses pubs, à côté du panneau du bloqueur de RustNgo : 5 éléments bloqués sur cette page"> |
| **Traduction des scans** : les bulles sont lues dans l'image, traduites et redessinées à leur place. | **Bloqueur de pubs et de pisteurs**, avec une vérification passive de la sécurité du site. |
| <img src="docs/screenshots/flights-fr.png" alt="La page Vols pas chers de RustNgo avec une recherche Lyon – Barcelone"> | <img src="docs/screenshots/reader-fr.png" alt="Le même article en mode lecture dans RustNgo, avec la taille du texte, les thèmes et les boutons Lire plus tard et Écouter"> |
| **Vols pas chers** : tous les aéroports autour de chez vous, les prix affichés dans RustNgo. | **Mode lecture**, avec la lecture à voix haute et « Lire plus tard » (gardé hors ligne). |
| <img src="docs/screenshots/bookmarks-bar-fr.png" alt="Un article dans RustNgo avec la barre de favoris sous la barre d'adresse et son dossier Docs ouvert en menu avec Tout ouvrir (2 onglets)"> | |
| **Barre de favoris**, avec dossiers, glisser-déposer et modification de chaque favori. | |

*Captures faites sur la version Linux (l'interface est la même sous Windows), avec un profil neuf. La page de BD est une démo originale dessinée pour ce README ; ses bulles ont été traduites par le traducteur hors ligne de RustNgo.*

## Fonctions

- **Bloqueur de pubs et de pisteurs** : moteur [adblock-rust](https://github.com/brave/adblock-rust) avec les listes EasyList, EasyPrivacy, Liste FR et uBlock, plus un filtre réseau local qui coupe les régies avant la connexion. Les listes de uBlock Origin ont seules droit à ses scriptlets « de confiance » (réécriture des réponses du lecteur, comme contre le mur anti-bloqueur de YouTube) ; mises à jour chaque jour. Désactivable site par site.
- **Fenêtres surgissantes bloquées**, y compris dans les lecteurs vidéo intégrés.
- **Navigation privée dans le même onglet** (`Ctrl+Maj+N`).
- **Téléchargements** : suppression automatique des fichiers récupérés en privé, nettoyage des anciens vers la corbeille.
- **Nettoyage et optimisation du PC** : fichiers temporaires, caches, programmes au démarrage, mode d'alimentation, point de restauration.
- **Sécurité des sites (analyse passive)** : alerte en cas d'erreur de base de données affichée, de mot de passe demandé sans chiffrement, de bibliothèques avec failles connues (CVE) ou de logiciel serveur en fin de vie. Aucun test n'est envoyé aux sites.
- **Barre de favoris** (toujours, seulement sur les nouveaux onglets, ou jamais) : dossiers en menus avec « Tout ouvrir », rangement par glisser-déposer, modification du nom, de l'adresse et du dossier, icônes des sites. **Import des favoris** depuis Chrome, Edge, Brave ou Vivaldi, barre comprise.
- **Extensions de Chrome et d'Edge** (Windows) : sur la page d'une extension du Chrome Web Store ou d'Edge Add-ons, cliquer sur « Ajouter à RustNgo » dans la barre d'adresse (le bouton « Ajouter à Chrome » du Chrome Web Store marche aussi). Le paquet est téléchargé depuis la boutique, décompressé et chargé par l'API d'extensions de WebView2 avec son identifiant d'origine (Proton Pass, Bitwarden, Video Speed Controller… marchent comme d'habitude). Chaque extension est vérifiée d'après son manifeste : « Compatible », « Compatible en partie » (avec ce qui manquera) ou « Ancien format » (Manifest V2, que Chrome et Edge ne chargent plus), et RustNgo signale celles qui font doublon avec une fonction intégrée (bloqueur, mode sombre, traduction…). Les boutons de la barre ouvrent la fenêtre de l'extension ; le panneau Extensions sert à les activer, épingler, régler ou retirer, ou à charger une extension décompressée. Pas sous Linux (WebKitGTK ne gère pas les extensions).
- **Vols pas chers** (bouton avion) : à partir de votre ville, RustNgo trouve tous les aéroports dans un rayon choisi, affiche les prix directement (données Aviasales via l'API Travelpayouts, avec votre propre clé gratuite, chiffrée pour votre compte Windows ; sans clé, la recherche s'ouvre sur Aviasales), un calendrier des prix et des alertes de baisse ; il prépare aussi les recherches sur Kayak, Skyscanner et Google Vols, avec les pièges à éviter avant de payer. Données des aéroports : [OurAirports](https://ourairports.com/data/) (domaine public).
- **Traduction des scans** (bouton 文A) : les bulles des manhwa, manga, manhua et scans anglais sont lues sur l'image (OCR de Windows) et remplacées par leur traduction (français, anglais, chinois ou turc ; le turc passe par Google), à la taille et au style de l'original. Noms et clans gardés tels quels, corrections retenues pour toute la série, images AVIF prises en charge.
- **Sous-titres et textes de page en français** : fichiers `.vtt`, `.srt` et `.ass`, pistes des vidéos, sous-titres affichés par les lecteurs ; bouton « Traduire le texte de la page ».
- **Traducteur hors ligne sur le PC** (`rustngo-traducteur.exe`) : modèles OPUS-MT compressés, moteur ONNX Runtime, vers le français, l’anglais ou le chinois. Il prend le relais quand Google refuse, ou remplace Google entièrement (réglage « Service de traduction »). Les modèles se téléchargent une seule fois, version figée et vérifiée par empreinte SHA-256.
- **Barre d'adresse** avec suggestions pendant la frappe (onglets ouverts, favoris, historique, commandes comme « paramètres » ou « vols ») et recherche dans les onglets (`Ctrl+Maj+A`).
- **Interface épurée et à la carte** : une barre d'outils réduite à l'essentiel, un menu ⋮ avec toutes les fonctions, et chaque bouton à afficher ou cacher (clic droit sur un bouton, ou Paramètres > Apparence). Paramètres > Fonctions coupe ce qui ne sert pas (vols, traduction des scans, bibliothèque, extensions…) : la fonction disparaît des menus et ne tourne plus en arrière-plan. Le bouton ⚙ ouvre des réglages rapides sur le côté ; tous les autres sont dans l'onglet **Paramètres**, rangés par thème avec une recherche, comme dans Chrome.
- **Page Nouvel onglet** avec « Reprendre la lecture » (dernier chapitre de chaque série et où la lecture s'est arrêtée), favoris et sites les plus visités ; **plein écran** (`F11`).
- **Page des nouveautés** et **mises à jour sans fermer à la main** : quand une nouvelle version est prête, RustNgo propose de redémarrer et rouvre les onglets.
- **Navigateur par défaut** : un bouton dans les Paramètres inscrit RustNgo auprès de Windows ; les liens cliqués dans les autres applications s'ouvrent dans un nouvel onglet.
- **Statistiques du bloqueur** (jour par jour, domaines les plus bloqués) et **« Lire plus tard »** : le texte d'un article gardé sur l'appareil, lisible sans connexion.
- **Synchronisation PC ↔ téléphone (désactivée par défaut)** : favoris, historique, lectures de scans et onglets ouverts, échangés directement par le Wi-Fi de la maison. Association avec un code à 6 chiffres comparé sur les deux écrans (échange de clés X25519), puis chaque échange est chiffré (ChaCha20-Poly1305). Aucun serveur, rien ne passe par Internet.
- **Assistant Claude (optionnel, désactivé par défaut)** : accès local uniquement (canal nommé Windows + jeton aléatoire), confirmation à chaque action, onglets privés et sites sensibles exclus.

## Installer

1. Téléchargez [`RustNgo-windows-x64.zip`](https://github.com/Ardiiigamer/RustNgo/releases/latest/download/RustNgo-windows-x64.zip).
2. Extrayez le dossier (clic droit > « Extraire tout ») sur votre disque.
3. Lancez `RustNgo.exe`. Le programme n'étant pas encore signé, Windows peut afficher « Windows a protégé votre ordinateur » : « Informations complémentaires » puis « Exécuter quand même ».

Configuration requise : Windows 10 ou 11 (64 bits) avec le [runtime WebView2](https://developer.microsoft.com/microsoft-edge/webview2/), déjà présent sur la plupart des PC.

Chaque version publiée est accompagnée de son empreinte SHA-256 (`.sha256`) pour vérifier le téléchargement.

### Linux

Debian, Ubuntu, Mint : téléchargez [`RustNgo-linux-amd64.deb`](https://github.com/Ardiiigamer/RustNgo/releases/latest/download/RustNgo-linux-amd64.deb) et ouvrez-le (ou `sudo apt install ./RustNgo-linux-amd64.deb`). Les dépendances s'installent avec.

Autres distributions :

1. Installez WebKitGTK 4.1 si besoin : `sudo apt install libwebkit2gtk-4.1-0` (Ubuntu 22.04+, Debian 12+, Mint 21+), `sudo dnf install webkit2gtk4.1` (Fedora) ou `sudo pacman -S webkit2gtk-4.1` (Arch).
2. Téléchargez [`RustNgo-linux-x86_64.tar.gz`](https://github.com/Ardiiigamer/RustNgo/releases/latest/download/RustNgo-linux-x86_64.tar.gz) et extrayez-le.
3. Lancez `./installer.sh` dans le dossier : RustNgo est copié dans `~/.local/share/RustNgo/app` et ajouté au menu des applications.

La fenêtre saccade, clignote ou reste blanche (souvent Wayland avec une carte NVIDIA) ? Avec le pilote NVIDIA, RustNgo coupe déjà tout seul le rendu DMA-BUF de WebKit. Sinon, choisissez un autre mode dans Paramètres > Performances > « Affichage des pages » (Compatible, Sans accélération graphique ou Passer par XWayland), puis relancez. Le mode utilisé est noté dans `~/.local/share/RustNgo/debug.log`.

La version Linux reprend le code de la version Windows (onglets, groupes, panneaux, historique, favoris, téléchargements, vols, traduction des pages, accès Claude) avec le moteur WebKitGTK. Le blocage passe par les règles de blocage de WebKit (mêmes listes que sous Windows), le filtre réseau local et le masquage des emplacements. La traduction des scans lit le texte des images avec Tesseract (`sudo apt install tesseract-ocr tesseract-ocr-kor tesseract-ocr-jpn`). Les outils propres à Windows n'y sont pas.

### Android (version de test)

Téléchargez [`RustNgo-android.apk`](https://github.com/Ardiiigamer/RustNgo/releases/latest/download/RustNgo-android.apk) sur le téléphone, ouvrez-le et autorisez l'installation depuis cette source quand Android le demande. Android 7 ou plus récent. Ensuite, l'appli vérifie elle-même les nouvelles versions sur GitHub (empreinte SHA-256 contrôlée, installation confirmée par Android).

La version Android reprend le même cœur que la version Windows (bloqueur, anti-pop-up, alerte de sécurité) avec une interface pensée pour le téléphone : barre d'adresse en bas avec suggestions, onglets, navigation privée dans le même onglet (Android System WebView récent requis), favoris, historique, téléchargements, vidéo en plein écran, prix des vols, navigateur par défaut, traduction des pages et des sous-titres, mode sombre des sites, reprise de lecture des scans, synchronisation avec le PC. Le nettoyage du PC et l'assistant Claude restent propres à Windows.

## Raccourcis

| Raccourci | Action |
|---|---|
| `Ctrl+T` / `Ctrl+W` | Nouvel onglet / fermer l'onglet |
| `Ctrl+Maj+T` | Rouvrir l'onglet fermé |
| `Ctrl+Maj+N` | Passer l'onglet en navigation privée (et revenir) |
| `Ctrl+L` ou `F6` | Barre d'adresse (flèches pour choisir une suggestion, `Échap` pour fermer la liste) |
| `Ctrl+Maj+A` | Chercher parmi les onglets ouverts |
| `Ctrl+D` / `Ctrl+Maj+O` | Ajouter aux favoris / panneau des favoris |
| `Ctrl+H` / `Ctrl+J` | Historique / téléchargements |
| `F11` / `Échap` | Plein écran / en sortir |
| `F12` | Outils de développement |

## Données et vie privée

- Réglages, historique, favoris et téléchargements : `%APPDATA%\RustNgo`. Cache et listes de filtres : `%LOCALAPPDATA%\RustNgo`.
- RustNgo n'envoie aucune statistique d'utilisation. Il télécharge les listes de filtres depuis leurs sites officiels et, à la première utilisation d'une langue, les modèles du traducteur depuis Hugging Face. Le moteur WebView2 suit les paramètres de diagnostic de Windows.
- **Traduction** : avec le service Google (réglage par défaut), le texte à traduire (bulles, sous-titres, texte de la page) est envoyé à Google, sans cookies ni compte. Avec « Traducteur du PC uniquement », tout reste sur l'ordinateur.
- **Navigation privée** : aucune traduction, page ou position de lecture n'est gardée sur le disque, et les sites visités n'apparaissent pas dans le journal.
- Traductions en cache, pages gardées (option « Garder les pages pour améliorer », 300 Mo au plus) et traducteur : `%LOCALAPPDATA%\RustNgo`.
- **Synchronisation avec le téléphone** : désactivée, RustNgo n'écoute pas sur le réseau. Activée, il écoute sur le port 47821 (TCP, échanges) et 47822 (UDP, pour que le téléphone le trouve), ne répond qu'aux adresses du réseau local, et n'accepte une association que dans les 5 minutes suivant un clic sur « Associer un téléphone », après comparaison du code. Sous Windows, autorisez RustNgo pour les « Réseaux privés » seulement.
- Pour désinstaller : supprimez le dossier du programme et les deux dossiers ci-dessus.

## Compiler

RustNgo se compile depuis Linux (ou WSL) vers Windows avec mingw-w64 :

```sh
sudo apt install mingw-w64            # Debian / Ubuntu
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
cargo test --lib                       # tests (multiplateformes)
```

Les fichiers produits sont dans `target/x86_64-pc-windows-gnu/release/`.

Pour Linux (bibliothèques de développement WebKitGTK 4.1) :

```sh
sudo apt install libwebkit2gtk-4.1-dev libsoup-3.0-dev libgtk-3-dev   # Debian / Ubuntu
cargo build --release                                                  # target/release/RustNgo
```

Le traducteur hors ligne est un programme à part :

```sh
cd traducteur
cargo build --release --target x86_64-pc-windows-gnu   # rustngo-traducteur.exe
```

Il charge `onnxruntime.dll` (ONNX Runtime 1.32, processeur), à placer à côté de `RustNgo.exe` : on la trouve dans le paquet `onnxruntime` de PyPI (`onnxruntime/capi/onnxruntime.dll` du fichier `win_amd64`). Le workflow de publication la récupère tout seul.

Pour Android (SDK Android avec le NDK, `cargo install cargo-ndk`, cibles `aarch64-linux-android`, `armv7-linux-androideabi`, `x86_64-linux-android`) :

```sh
cd android
./gradlew assembleRelease      # compile aussi le cœur Rust (android/rust) avec cargo-ndk
```

L'APK est dans `android/app/build/outputs/apk/release/`. Sans clé de publication (`android/keystore.properties`, jamais versionnée), il est signé avec la clé de débogage. Copiez `WebView2Loader.dll` (dans `target/.../build/webview2-com-sys-*/out/x64/`) à côté de `RustNgo.exe`.

Publier une version : sur la page « Releases », créez une version avec une étiquette `vX.Y.Z`. Le workflow [`release.yml`](.github/workflows/release.yml) compile, teste et y joint le `.zip`.

### Organisation du code

| Dossier | Contenu |
|---|---|
| `src/filters.rs`, `assets/` | Moteur de blocage, règles intégrées, scripts anti-pop-up et anti-pub |
| `src/security.rs`, `assets/security.js` | Analyse passive de la sécurité des sites |
| `src/store.rs`, `src/import.rs` | Réglages, historique, favoris, import Chrome / Edge |
| `src/sync.rs`, `src/app/phone.rs` | Synchronisation PC ↔ téléphone : association, chiffrement, fusion des favoris |
| `src/cleaner.rs` | Nettoyage du PC |
| `src/mcp.rs`, `src/bin/rustngo-mcp.rs` | Serveur MCP local pour l'assistant Claude |
| `src/scans.rs`, `src/app/ocr.rs`, `assets/scans.js` | Traduction des scans : nettoyage de l'OCR, mise en page dans les bulles, noms, mémoire par série |
| `src/translate.rs`, `assets/translate.js` | Sous-titres (VTT, SRT, ASS) et textes de page |
| `traducteur/`, `src/app/local.rs` | Traducteur hors ligne (OPUS-MT + ONNX Runtime) et son pilotage |
| `src/flights.rs`, `ui/vols.html` | Vols pas chers et prix Aviasales |
| `src/players.rs` | Règles par lecteur vidéo intégré |
| `assets/perf.js` | Vidéos légères (formats décodés par la carte graphique), préchargement des liens |
| `examples/` | Outils d'étude et de mesure (rejouer des pages de scans, banc d'essai) |
| `src/app/` | Fenêtre, onglets, filtre réseau local ; `wv2.rs`/`sys.rs` (Windows, WebView2) et `wk.rs`/`sys_linux.rs` (Linux, WebKitGTK) |
| `packaging/linux/` | Installation sous Linux (`installer.sh`, lisez-moi) |
| `ui/` | Barre d'outils, suggestions, panneaux, pages Nouvel onglet et Nouveautés (HTML) |
| `android/` | Appli Android : Kotlin (`app/`) et pont JNI vers le cœur Rust (`rust/`) |
| `docs/` | Site web (GitHub Pages) |

## Banc d'essai

`RustNgo --banc banc/sites.json --sortie rapport` ouvre chaque site de la liste dans un profil neuf, d'abord avec le bloqueur puis sans. Pour chaque passage, il note le temps de chargement, les pages blanches, les erreurs JavaScript, les requêtes vues et bloquées, les pubs encore visibles, les murs anti-bloqueur et les captchas, ainsi que le temps passé dans les scripts, et prend une capture (Windows). Il essaie aussi quelques fonctions : retour, avance, fenêtres ouvertes par un site, zoom et navigation privée. Le résultat est un `rapport.html` lisible et un `rapport.json`, puis RustNgo se ferme.

Verdicts : **OK**, **gêné** (pubs visibles, mur, scripts lents), **cassé** (page blanche ou lecteur absent ; le rapport dit si le bloqueur est en cause), **non concluant** (captcha ou site injoignable depuis la machine de test). Le workflow « Banc d'essai » le lance chaque semaine sous Windows et Linux ; on peut aussi le lancer à la main depuis l'onglet Actions.

## Feuille de route

- Bibliothèque des séries suivies, avec signal de nouveau chapitre
- Mode lecture (défilement automatique, chapitre suivant enchaîné)
- Mode compact et écran partagé

## Contribuer

Les signalements et propositions sont bienvenus dans les [issues](https://github.com/Ardiiigamer/RustNgo/issues). Pour modifier le code, lisez d'abord le [guide de contribution](CONTRIBUTING.md) : organisation du projet, compilation, tests et recettes pour ajouter une fonction. Pour une faille de sécurité dans RustNgo, utilisez plutôt un [signalement privé](https://github.com/Ardiiigamer/RustNgo/security/advisories/new).

## Licence

RustNgo est distribué sous [licence MIT](LICENSE).

Composants tiers : [wry](https://github.com/tauri-apps/wry) et [tao](https://github.com/tauri-apps/tao) (MIT / Apache-2.0), [webview2-com](https://github.com/wravery/webview2-rs) (MIT), [adblock-rust](https://github.com/brave/adblock-rust) (MPL-2.0), [rusqlite](https://github.com/rusqlite/rusqlite) (MIT) et SQLite (domaine public), [serde](https://serde.rs) (MIT / Apache-2.0). Les listes de filtres (EasyList, EasyPrivacy, Liste FR, uBlock) ne sont pas incluses dans le dépôt : elles sont téléchargées depuis leurs sources et restent soumises à leurs propres licences.

Traduction et texte : voir [TIERS.md](TIERS.md) pour la liste complète (ONNX Runtime, modèles OPUS-MT, tokenizers, liste de mots wordfreq, polices Shantell Sans, Patrick Hand, Bangers et ZCOOL KuaiLe) et leurs licences.
