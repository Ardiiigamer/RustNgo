# Contribuer à RustNgo

Merci de vouloir améliorer RustNgo. Ce guide explique comment le projet est construit, comment le compiler et le tester, et comment ajouter une fonction sans casser ce qui marche.

*English speakers: issues and pull requests in English are welcome too. The code comments and the interface are in French.*

## Ce qui guide le projet

Quatre règles tranchent la plupart des décisions :

1. **Léger.** RustNgo doit rester fluide sur un portable modeste (2 cœurs, 8 Go de mémoire). Pas de dépendance lourde, pas de boucle qui tourne en fond : tout est déclenché par des événements. Une fonction qui ralentit le démarrage ou la navigation doit pouvoir se désactiver.
2. **Respect de la vie privée.** Aucune statistique d'utilisation, aucun envoi de données. Les onglets privés ne laissent aucune trace. L'accès de l'assistant Claude est désactivé par défaut et chaque action demande une confirmation.
3. **Passif face aux sites.** Le contrôle de sécurité lit seulement ce que le site affiche. On n'ajoute jamais de test actif (injection SQL, balayage de ports, envoi de charges) : ce serait attaquer des sites sans autorisation.
4. **Prudent avec le PC.** Le nettoyage ne touche qu'aux fichiers temporaires et aux caches, jamais aux documents, et ignore les fichiers récents ou en cours d'utilisation. Les programmes au démarrage sont désactivés, pas supprimés. Les téléchargements partent à la corbeille. Le panneau Système propose un point de restauration avant de modifier des réglages Windows.

## Compiler et tester

La compilation se fait depuis Linux ou WSL, vers Windows :

```sh
sudo apt install mingw-w64                 # Debian / Ubuntu
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
cargo test --release --lib                 # tests multiplateformes
```

Pour essayer votre version, copiez `RustNgo.exe` et `rustngo-mcp.exe` (dans `target/x86_64-pc-windows-gnu/release/`) avec `WebView2Loader.dll` (dans `target/.../build/webview2-com-sys-*/out/x64/`) dans un même dossier sur un PC Windows.

Avant d'ouvrir une demande de fusion (pull request) :

```sh
cargo fmt
cargo clippy --release --target x86_64-pc-windows-gnu
cargo test --release --lib
```

Le workflow [`ci.yml`](.github/workflows/ci.yml) relance les tests et la compilation Windows sur chaque demande.

### Déboguer

- **Journal** : RustNgo écrit dans `%LOCALAPPDATA%\RustNgo\debug.log` (création des onglets, requêtes vues et bloquées par page, filtre réseau, alertes de sécurité). Ajoutez vos lignes avec `debug_log(&self.paths, "…")`.
- **Pages web** : `F12` ouvre les outils de développement de l'onglet.
- **Interface** : la barre d'outils et les panneaux sont des pages HTML (dossier `ui/`). Vous pouvez les ouvrir dans un navigateur ordinaire avec un faux canal de messages, puis les alimenter depuis la console :

```js
// avant le chargement de la page (ou en extension « user script »)
Object.defineProperty(window, 'ipc', { value: Object.freeze({ postMessage: (m) => console.log('→ RustNgo', m) }) });
// puis, dans la console de toolbar.html :
U({ tabs: [{ id: 1, title: 'Exemple', url: 'https://exemple.fr/', private: false }], active: 0, url: 'https://exemple.fr/', blocked: 12, adblock: true });
// ou de panel.html :
P('shield', { host: 'exemple.fr', blockedPage: 12, blockedTotal: 340, adblock: true, lists: '…', domains: [], seen: 0 });
```

Attention : `window.ipc` est une propriété figée fournie par wry. Ne déclarez jamais de variable globale `ipc` dans les pages de l'interface (utilisez `send(...)`).

## Comment c'est construit

RustNgo est une fenêtre [tao](https://github.com/tauri-apps/tao) qui contient plusieurs vues [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/) créées avec [wry](https://github.com/tauri-apps/wry) :

```
┌─────────────────────────────────────────────┐
│ barre d'outils  (ui/toolbar.html)           │
├──────────────────────────────┬──────────────┤
│ onglet actif (une vue        │ panneau      │
│ WebView2 par onglet)         │ (ui/panel.html)
└──────────────────────────────┴──────────────┘
```

- La barre et les panneaux sont servis par le protocole interne `rustngo://localhost/…` (`serve_ui`). Ils parlent au programme par messages JSON (`window.ipc.postMessage`), reçus dans `on_toolbar` et `on_panel`. Le programme leur renvoie l'état avec `U(état)` pour la barre et `P(type, données)` pour les panneaux.
- Tout passe par une seule boucle d'événements (`Ev` dans `src/app/mod.rs`). Les travaux lents (listes de filtres, import Chrome, nettoyage…) tournent dans un fil séparé et renvoient leur résultat par `proxy.send_event(Ev::…)`. **On ne bloque jamais le fil de l'interface.**

### Organisation du code

| Fichier | Rôle |
|---|---|
| `src/lib.rs` et `src/*.rs` | Cœur **multiplateforme**, testable sous Linux : filtres, sécurité, stockage, import, nettoyage, MCP |
| `src/filters.rs` | Moteur de blocage (adblock-rust), listes, règles intégrées, scripts injectés, script PAC du filtre réseau |
| `src/security.rs` | Évaluation des failles à partir du rapport de `assets/security.js` et des en-têtes HTTP |
| `src/store.rs` | Réglages (`Settings`), historique, favoris, téléchargements, session, chemins des données |
| `src/import.rs` | Import des favoris et de l'historique de Chrome, Edge, Brave, Vivaldi |
| `src/cleaner.rs` | Catégories de nettoyage du PC (analyse et suppression) |
| `src/mcp.rs`, `src/bin/rustngo-mcp.rs` | Serveur MCP pour l'assistant Claude (relais vers un canal nommé local) |
| `src/app/mod.rs` | Fenêtre, onglets, événements, panneaux, raccourcis (**Windows**) |
| `src/app/wv2.rs` | Appels directs à l'API WebView2 (interception, veille des onglets, données…) |
| `src/app/proxy.rs` | Filtre réseau local (mandataire 127.0.0.1 piloté par le script PAC) |
| `src/app/features.rs`, `systools.rs` | Panneau Système (nettoyage, démarrage, alimentation) et accès Claude |
| `src/app/claude.rs` | Canal nommé et outils de l'assistant (lecture de page, clic, saisie) |
| `src/app/default_browser.rs` | Inscription comme navigateur par défaut, ouverture des liens externes |
| `src/app/sys.rs` | Petits utilitaires Windows : mise à jour, instance unique, corbeille… |
| `assets/` | Règles intégrées, scripts injectés dans les pages (anti-pop-up, garde anti-pub, YouTube, sécurité), icône |
| `ui/` | Barre d'outils, panneaux, page Nouvel onglet, outil Vols (`vols.html`, partagé avec Android) |
| `android/app/` | Appli Android (Kotlin, sans bibliothèque d'interface lourde) |
| `android/rust/` | Pont JNI : expose le cœur `src/*.rs` à l'appli Android |
| `docs/` | Site web (GitHub Pages) |

Règle d'or : ce qui peut être écrit sans Windows va dans `src/*.rs`, avec des tests. `src/app/` ne contient que le branchement sur Windows et WebView2. C'est ce qui permet à la version Android d'utiliser exactement le même bloqueur et la même analyse de sécurité, et rendra possible une version Linux.

### Version Android

L'appli Android (`android/`) affiche les pages avec Android System WebView. Le blocage passe par `shouldInterceptRequest`, les scripts anti-pop-up par `addDocumentStartJavaScript`, et la navigation privée par un profil WebView séparé, effacé quand plus aucun onglet privé n'est ouvert. Pour compiler : SDK Android avec NDK, `cargo install cargo-ndk`, les cibles Rust Android, puis `./gradlew assembleRelease` dans `android/` (la tâche `cargoNdk` compile le pont Rust). Ajoutez `-PsansRust` pour ne recompiler que la partie Kotlin.

### Le blocage en trois couches

1. **Filtre réseau** (`proxy.rs`) : un script PAC envoie les domaines publicitaires connus vers un petit mandataire local, qui refuse la connexion. Tout le reste va en direct.
2. **Interception WebView2** (`wv2::on_resource`) : chaque requête est jugée par adblock-rust ; on bloque, on laisse passer ou on remplace par une ressource neutre.
3. **Scripts dans les pages** (`assets/guard.js`, `antipopup.js`, `scriptlets.js`, `youtube.js`) : injectés avant les scripts du site, y compris dans les lecteurs vidéo intégrés.

## Recettes

**Ajouter un raccourci clavier** : une ligne dans `key_action` (code de touche Windows), le nom de l'action traité dans `action()`, et la même touche dans `ui/toolbar.html` pour quand la barre a le focus.

**Ajouter un réglage** : un champ dans `Settings` (`src/store.rs`) avec sa valeur par défaut (le fichier reste compatible grâce à `#[serde(default)]`), une ligne dans `SCHEMA` de `ui/panel.html`, et si besoin une réaction dans `set_setting`.

**Ajouter un panneau** : un nom dans `toggle_panel`, ses données dans `panel_data`, ses messages dans `on_panel`, et une fonction `R.<nom>` dans `ui/panel.html`.

**Bloquer une nouvelle régie** : ajoutez la règle dans `assets/builtin-filters.txt` (syntaxe Adblock / uBlock), avec un commentaire qui explique d'où elle vient. Si la régie change de domaine sans arrêt, préférez une règle sur la forme de l'adresse, comme celles déjà présentes.

**Ajouter un contrôle de sécurité** : collectez l'indice dans `assets/security.js` (lecture seule, aucune requête réseau), évaluez-le dans `assess` (`src/security.rs`) avec un niveau de 0 à 3, et ajoutez un test. Une faille de bibliothèque se déclare dans `VULNS` avec son numéro CVE et la version qui la corrige.

## Textes de l'interface

- L'application tutoie l'utilisateur (« Désactive-le ici si… ») ; le site web le vouvoie.
- Des phrases simples, des verbes d'action sur les boutons (« Mettre à jour les listes », pas « Valider »).
- Un message d'erreur dit ce qui s'est passé et quoi faire.

## Proposer une modification

1. Créez une branche à partir de `main`.
2. Gardez chaque demande de fusion centrée sur un seul sujet.
3. Décrivez ce qui change pour l'utilisateur, et comment vous l'avez testé (version de Windows, sites essayés).
4. Pour une modification visible, joignez une capture d'écran.

Une faille de sécurité dans RustNgo ne se signale pas dans une issue publique : utilisez le [signalement privé](https://github.com/Ardiiigamer/RustNgo/security/advisories/new).

## Publier une version (mainteneurs)

1. Augmentez `version` dans `Cargo.toml` : la mise à jour automatique compare ce numéro.
2. Fusionnez dans `main`, puis créez une version sur la page « Releases » avec l'étiquette `vX.Y.Z`.
3. Le workflow [`release.yml`](.github/workflows/release.yml) compile, teste et joint `RustNgo-windows-x64.zip` et son empreinte SHA-256.

## Idées pour commencer

- Mode compact (barre d'outils qui se cache) et écran partagé (deux onglets côte à côte)
- Outil Vols : alertes de prix, plus de comparateurs
- Version Linux : nouvelle couche d'affichage avec WebKitGTK, en réutilisant `src/*.rs`
- Version Android : caméra et micro pour les sites, recherche dans la page, liste des téléchargements intégrée
- Traduction anglaise de l'interface

En contribuant, vous acceptez que votre code soit publié sous la [licence MIT](LICENSE) du projet.
