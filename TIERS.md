# Composants tiers

RustNgo est sous [licence MIT](LICENSE). Il s'appuie sur les composants suivants, chacun sous sa propre licence.

## Programme

| Composant | Rôle | Licence |
|---|---|---|
| [wry](https://github.com/tauri-apps/wry), [tao](https://github.com/tauri-apps/tao) | Fenêtre et WebView2 | MIT / Apache-2.0 |
| [webview2-com](https://github.com/wravery/webview2-rs), [windows-rs](https://github.com/microsoft/windows-rs) | Accès à WebView2 et à Windows | MIT / Apache-2.0 |
| [adblock-rust](https://github.com/brave/adblock-rust) | Moteur de blocage | MPL-2.0 |
| [rusqlite](https://github.com/rusqlite/rusqlite), SQLite | Import de l'historique des autres navigateurs | MIT ; domaine public |
| [serde](https://serde.rs), serde_json | Fichiers JSON | MIT / Apache-2.0 |
| [regex](https://github.com/rust-lang/regex) | Nettoyage du texte lu | MIT / Apache-2.0 |
| [zip](https://github.com/zip-rs/zip2), [flate2](https://github.com/rust-lang/flate2-rs), [zlib-rs](https://github.com/trifectatechfoundation/zlib-rs) | Décompression des extensions de Chrome et d’Edge | MIT ; MIT / Apache-2.0 ; Zlib |

## Traducteur hors ligne (`traducteur/`)

| Composant | Rôle | Licence |
|---|---|---|
| [ONNX Runtime](https://github.com/microsoft/onnxruntime) (`onnxruntime.dll`, non incluse dans le dépôt) | Calcul des modèles | MIT |
| [ort](https://github.com/pykeio/ort) | Liaison Rust vers ONNX Runtime | MIT / Apache-2.0 |
| [tokenizers](https://github.com/huggingface/tokenizers) | Découpage du texte pour les modèles | Apache-2.0 |
| [whatlang](https://github.com/greyblake/whatlang-rs) | Détection de la langue | MIT |
| [sha2](https://github.com/RustCrypto/hashes) | Vérification des modèles téléchargés | MIT / Apache-2.0 |
| Modèles [OPUS-MT](https://github.com/Helsinki-NLP/Opus-MT) (Université d'Helsinki), version ONNX de [Xenova](https://huggingface.co/Xenova) | Traduction (téléchargés à la première utilisation, non inclus) | CC BY 4.0 (anglais → chinois : Apache 2.0) |

Les modèles OPUS-MT sont l'œuvre de Jörg Tiedemann et de l'équipe Language Technology de l'Université d'Helsinki : Tiedemann, J. et Thottingal, S. (2020), *OPUS-MT — Building open translation services for the World*, EAMT 2020.

## Fichiers du dépôt sous une autre licence

| Fichier | Contenu | Licence |
|---|---|---|
| `assets/en-mots.txt` | 60 000 mots anglais courants, pour corriger les lettres mal lues des scans ; tirés de [wordfreq](https://github.com/rspeer/wordfreq) (Robyn Speer) | CC BY-SA 4.0 (voir `assets/en-mots.LICENCE.txt`) |
| `assets/en-paires.bin` | 119 000 paires de mots anglais courantes (« shut up », « go back ») avec leur nombre, pour corriger une lettre mal lue d'après les mots voisins ; comptées par RustNgo dans une cinquantaine de romans du domaine public du [Projet Gutenberg](https://www.gutenberg.org/) (Conan Doyle, Twain, Stevenson, Verne, Wells, Burroughs…) | Domaine public (comptes établis par RustNgo) |
| `assets/fonts/` | Polices Shantell Sans, Patrick Hand, Bangers et ZCOOL KuaiLe (chinois), réduites aux lettres utiles par `tools/polices.py`, pour les bulles traduites | SIL Open Font License 1.1 (fichiers `*-OFL.txt`) |
| `assets/airports.json` | Aéroports, d'après [OurAirports](https://ourairports.com/data/) | Domaine public |
| `assets/readability.js` | [Readability](https://github.com/mozilla/readability) de Mozilla (version 0.6.0), pour le mode lecture des articles | Apache-2.0 (voir `assets/readability-LICENSE.md`) |
