<p align="center">
  <img src="docs/icon-256.png" width="128" height="128" alt="RustNgo icon: two white chevrons on a rounded blue-violet square">
</p>

<h1 align="center">RustNgo</h1>

**The lightweight browser that cleans up the web.** RustNgo is a free, open-source browser for Windows, Linux and Android, written in Rust. It blocks ads and trackers, translates comic scans (manhwa, manga, manhua), web pages and video subtitles, switches a tab to private browsing with one shortcut, syncs your phone and PC over your home Wi-Fi without any server, and warns you when a site shows signs of a security flaw.

Download: [Windows](https://github.com/Ardiiigamer/RustNgo/releases/latest/download/RustNgo-windows-x64.zip) · [Linux (.deb)](https://github.com/Ardiiigamer/RustNgo/releases/latest/download/RustNgo-linux-amd64.deb) · [Linux (.tar.gz)](https://github.com/Ardiiigamer/RustNgo/releases/latest/download/RustNgo-linux-x86_64.tar.gz) · [Android](https://github.com/Ardiiigamer/RustNgo/releases/latest/download/RustNgo-android.apk) · Website: <https://ardiiigamer.github.io/RustNgo/>

*[Version française](README.fr.md) · [中文简介](#中文简介)*

The interface is available in **English, French and Chinese (Simplified)**. RustNgo follows the system language; you can change it in Settings > Language and translation.

<p align="center">
  <img src="docs/screenshots/scan-translation-en.png" width="760" alt="A two-panel Korean comic page next to the same page with its three speech bubbles translated into English by RustNgo">
</p>

## Screenshots

| | |
|---|---|
| <img src="docs/screenshots/scan-browser-en.png" alt="RustNgo showing a comic chapter with its speech bubbles translated into English, and the scan translation panel"> | <img src="docs/screenshots/blocker-en.png" alt="A news article with its ads removed, next to RustNgo's blocker panel: 5 items blocked on this page"> |
| **Scan translation**: the bubbles are read from the image, translated and redrawn in place. | **Ad and tracker blocker**, with a passive security check of the site. |
| <img src="docs/screenshots/flights-en.png" alt="RustNgo's Cheap flights page with a Lyon to Barcelona search"> | <img src="docs/screenshots/reader-en.png" alt="The same news article in RustNgo's reader mode, with text size, themes, Read later and Listen buttons"> |
| **Cheap flights**: every airport around your city, prices shown in RustNgo. | **Reader mode**, with read aloud and Read later (kept offline). |
| <img src="docs/screenshots/bookmarks-bar-en.png" alt="A news article in RustNgo with the bookmarks bar under the address bar and its Docs folder open as a menu with Open all (2 tabs)"> | |
| **Bookmarks bar**, with folders, drag and drop and per-bookmark editing. | |

*Captured on the Linux version (the interface is the same on Windows), with a fresh profile. The comic page is an original demo drawn for this README; its bubbles were translated by RustNgo's offline translator.*

## What's inside

RustNgo is one Rust code base with a thin layer per platform:

| Platform | Web engine | Shell |
|---|---|---|
| Windows 10/11 | Microsoft Edge WebView2 (COM, via [webview2-com](https://github.com/wravery/webview2-rs)) | [wry](https://github.com/tauri-apps/wry) + [tao](https://github.com/tauri-apps/tao), Win32 |
| Linux | WebKitGTK 4.1 (via [webkit2gtk-rs](https://github.com/tauri-apps/webkit2gtk-rs)) | wry + tao, GTK 3 |
| Android 7+ | Android System WebView | Kotlin UI, Rust core through JNI |

The browser UI (toolbar, side panels, new-tab page) is HTML rendered in its own web views, talking to Rust over IPC. Everything that does not depend on the OS lives in a plain library crate (`src/lib.rs`) that is tested on any platform with `cargo test --lib`.

## Features

- **Ad and tracker blocker**: [adblock-rust](https://github.com/brave/adblock-rust) (Brave's engine) with EasyList, EasyPrivacy, Liste FR and uBlock filters, plus a local network filter (a small HTTP/HTTPS proxy in Rust) that cuts ad servers before the connection opens. uBlock Origin's own lists may use its trusted scriptlets (rewriting player responses, as they do against YouTube's anti-ad-blocker wall); other lists and personal rules may not. Lists are refreshed daily. On Linux the same lists are also compiled into WebKit content-blocker rules. Can be turned off per site.
- **Pop-up blocking**, including inside embedded video players, with per-player rules.
- **Blocker statistics**: blocked items per day, most blocked domains, estimated data saved. Kept on the device; domains are never recorded in private browsing.
- **Same-tab private browsing** (`Ctrl+Shift+N`).
- **Comic scan translation** (文A button): speech bubbles in manhwa, manga, manhua and English scans are read from the image (Windows OCR, or Tesseract on Linux), translated (into French, English, Chinese or Turkish; Turkish goes through Google), and redrawn in the bubble at the original size and style. Character names are kept, corrections are remembered per series, AVIF images are supported.
- **Page and subtitle translation**: `.vtt`, `.srt` and `.ass` files, video tracks, subtitles drawn by players; "Translate page text" button.
- **Offline translator** (`rustngo-traducteur.exe`, Windows): quantized OPUS-MT models on ONNX Runtime, into French, English or Chinese. It takes over when the online service refuses, or replaces it entirely. Models are downloaded once, pinned and checked by SHA-256.
- **Reader mode** ([Readability](https://github.com/mozilla/readability)) with **read aloud** (system voices; espeak-ng on Linux, Android TTS on the phone) and **Read later**: the article text is kept on the device and opens offline in a script-free page.
- **Phone ↔ PC sync** (off by default): bookmarks (three-way merge, deletions included), history, scan reading positions and open tabs, exchanged directly over the local network. Pairing uses an X25519 key exchange with a commitment and a 6-digit code compared on both screens; every exchange is then encrypted with ChaCha20-Poly1305. No server, nothing goes through the Internet.
- **Passive site security check**: warnings for exposed database errors, passwords sent without encryption, libraries with known CVEs, end-of-life server software. No probe is ever sent to the site.
- **Scan library**: follow a series, get notified of new chapters, resume where you stopped (chapter and scroll position).
- **Cheap flights** (plane button): finds every airport within a radius of your city and shows prices directly (Aviasales data through the Travelpayouts API, with your own free key, encrypted for your account), a price calendar and price-drop alerts. Without a key, the search opens on Aviasales.
- **PC cleaning and tuning** (Windows): temporary files, caches, startup programs, power plan, restore point.
- **Windows taskbar integration**: jump list (new tab, private tab, flights, library, read later), download progress on the taskbar button.
- **A clean, customizable interface**: a slim toolbar, a ⋮ menu with every feature, and buttons you can show or hide (right-click a button, or Settings > Appearance). Settings > Features turns off what you don't use (flights, scan translation, library, extensions…): the feature leaves the menus and stops running in the background. The ⚙ button opens quick settings on the side; everything else is in a **Settings** tab, sorted by topic with a search box, as in Chrome.
- **Address bar** with suggestions while typing (open tabs, bookmarks, history, full-text search of visited pages, commands, search keywords like `yt cats`).
- **Bookmarks bar** (always, only on new tabs, or never): folders open as menus with "Open all", drag and drop to reorder, edit name/address/folder, site icons. **Bookmarks and history import** from Chrome, Edge, Brave or Vivaldi, bar included.
- **Chrome and Edge extensions** (Windows): open an extension's page on the Chrome Web Store or Edge Add-ons and click "Add to RustNgo" in the address bar (the Chrome Web Store's own "Add to Chrome" button works too). The package is downloaded from the store, unpacked and loaded through WebView2's extension API with its original ID (so Proton Pass, Bitwarden, Video Speed Controller… work as usual). Each extension is checked from its manifest: "Compatible", "Partly compatible" (with what will be missing) or "Old format" (Manifest V2, which Chrome and Edge no longer load), and RustNgo flags those that duplicate a built-in feature (blocker, dark mode, translation…). Toolbar buttons open the extension's popup; an Extensions panel enables, pins, configures or removes them, or loads an unpacked extension. Not available on Linux (WebKitGTK has no extension support).
- **Updates** checked on GitHub and verified by SHA-256 before install; you can also go back to an older version.
- **Claude assistant (optional, off by default)**: local MCP server only (named pipe or Unix socket plus a random token), confirmation for every action, private tabs and sensitive sites excluded.

## Install

### Windows

1. Download [`RustNgo-windows-x64.zip`](https://github.com/Ardiiigamer/RustNgo/releases/latest/download/RustNgo-windows-x64.zip) and extract it.
2. Run `RustNgo.exe`. The program is not signed yet, so Windows may show "Windows protected your PC": click "More info", then "Run anyway".

Requires Windows 10 or 11 (64-bit) with the [WebView2 runtime](https://developer.microsoft.com/microsoft-edge/webview2/), already installed on most PCs. Every release ships with SHA-256 checksums (`.sha256`).

### Linux

Debian, Ubuntu, Mint: download [`RustNgo-linux-amd64.deb`](https://github.com/Ardiiigamer/RustNgo/releases/latest/download/RustNgo-linux-amd64.deb) and open it (or `sudo apt install ./RustNgo-linux-amd64.deb`).

Other distributions: install WebKitGTK 4.1 (`sudo dnf install webkit2gtk4.1`, `sudo pacman -S webkit2gtk-4.1`…), extract [`RustNgo-linux-x86_64.tar.gz`](https://github.com/Ardiiigamer/RustNgo/releases/latest/download/RustNgo-linux-x86_64.tar.gz) and run `./installer.sh`.

Optional: `tesseract-ocr` (plus `tesseract-ocr-kor`, `-jpn`, `-chi-sim`) for scan translation, `espeak-ng` for read aloud, `fonts-noto-cjk` for the Chinese interface.

Window stutters, flickers or stays blank (often Wayland with an NVIDIA card)? RustNgo already turns off WebKit's DMA-BUF renderer by itself with the NVIDIA driver. Otherwise pick another mode in Settings > Performance > "Page display" (Compatible, No graphics acceleration, or Go through XWayland), then restart. The mode used is written at the top of `~/.local/share/RustNgo/debug.log`. You can also test from a terminal: `WEBKIT_DISABLE_DMABUF_RENDERER=1 rustngo` or `GDK_BACKEND=x11 rustngo`.

### Android (preview)

Download [`RustNgo-android.apk`](https://github.com/Ardiiigamer/RustNgo/releases/latest/download/RustNgo-android.apk) on the phone and allow installing from this source. Android 7 or later. The app then checks GitHub for new versions itself (SHA-256 checked, install confirmed by Android).

## Keyboard shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl+T` / `Ctrl+W` | New tab / close tab |
| `Ctrl+Shift+T` | Reopen closed tab |
| `Ctrl+Shift+N` | Switch the tab to private browsing (and back) |
| `Ctrl+L` or `F6` | Address bar |
| `Ctrl+Shift+A` | Search open tabs |
| `Ctrl+D` / `Ctrl+Shift+O` | Bookmark / bookmarks panel |
| `Ctrl+H` / `Ctrl+J` | History / downloads |
| `F9` / `Ctrl+Shift+U` / `Alt+L` | Reader mode / read aloud / read later |
| `F11` | Full screen |

All shortcuts can be changed in Settings.

## Privacy

- No usage statistics are ever sent. RustNgo downloads filter lists from their official sources and, the first time a language is used, the offline translator models from Hugging Face.
- **Translation**: with the online service (default), the text to translate is sent to Google Translate, without cookies or account. With "PC translator only", everything stays on the computer.
- **Private browsing**: no translation, page, reading position or blocked domain is written to disk.
- **Phone sync**: when off, RustNgo does not listen on the network. When on, it listens on TCP 47821 and UDP 47822, answers local-network addresses only, and accepts a new pairing only for 5 minutes after you click "Pair a phone".
- Data folders: `%APPDATA%\RustNgo` and `%LOCALAPPDATA%\RustNgo` on Windows, `~/.config/RustNgo` and `~/.local/share/RustNgo` on Linux.

## Build

Windows (cross-compiled from Linux or WSL with mingw-w64):

```sh
sudo apt install mingw-w64
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
cargo test --lib                       # platform-independent tests
```

Copy `WebView2Loader.dll` (from `target/.../build/webview2-com-sys-*/out/x64/`) next to `RustNgo.exe`.

Linux:

```sh
sudo apt install libwebkit2gtk-4.1-dev libsoup-3.0-dev libgtk-3-dev
cargo build --release                  # target/release/RustNgo
```

Android (Android SDK with the NDK, `cargo install cargo-ndk`, targets `aarch64-linux-android`, `armv7-linux-androideabi`, `x86_64-linux-android`):

```sh
cd android
./gradlew assembleRelease              # also builds the Rust core (android/rust) with cargo-ndk
```

The offline translator is a separate program in `traducteur/` (it loads `onnxruntime.dll`, ONNX Runtime 1.32 CPU, placed next to `RustNgo.exe`). The [`release.yml`](.github/workflows/release.yml) workflow builds, tests and packages everything when a `vX.Y.Z` release is created.

### Code map

| Path | Contents |
|---|---|
| `src/filters.rs`, `assets/` | Blocking engine, built-in rules, anti-pop-up and anti-ad scripts |
| `src/security.rs`, `assets/security.js` | Passive site security analysis |
| `src/store.rs`, `src/import.rs` | Settings, history, bookmarks, Chrome / Edge import |
| `src/sync.rs`, `src/app/phone.rs` | Phone ↔ PC sync: pairing, encryption, bookmark merge |
| `src/stats.rs`, `src/later.rs` | Blocker statistics, read later |
| `src/i18n.rs`, `i18n/` | Interface languages (English, French, Chinese) |
| `src/scans.rs`, `src/app/ocr.rs`, `assets/scans.js` | Scan translation: OCR cleanup, bubble layout, names, per-series memory |
| `src/translate.rs`, `assets/translate.js` | Subtitles (VTT, SRT, ASS) and page text |
| `traducteur/`, `src/app/local.rs` | Offline translator (OPUS-MT + ONNX Runtime) |
| `src/flights.rs`, `ui/vols.html` | Cheap flights and Aviasales prices |
| `src/cleaner.rs` | PC cleaning |
| `src/mcp.rs`, `src/bin/rustngo-mcp.rs` | Local MCP server for the Claude assistant |
| `src/app/` | Window, tabs, local network filter; `wv2.rs`/`sys.rs` (Windows, WebView2) and `wk.rs`/`sys_linux.rs` (Linux, WebKitGTK) |
| `ui/` | Toolbar, suggestions, panels, new-tab and release-notes pages (HTML) |
| `android/` | Android app: Kotlin (`app/`) and JNI bridge to the Rust core (`rust/`) |
| `packaging/linux/` | Linux packaging (`.deb`, `installer.sh`) |

## Test bench

`RustNgo --banc banc/sites.json --sortie report` opens each site in the list in a fresh profile, first with the blocker and then without. For each pass it records load time, blank pages, JavaScript errors, requests seen and blocked, ads still visible, anti-blocker walls, captchas and time spent in scripts, and takes a screenshot (Windows). It also checks a few features: back, forward, windows opened by a site, zoom and private browsing. The result is a readable `rapport.html` plus `rapport.json`, then RustNgo quits.

Verdicts: **OK**, **bothered** (visible ads, wall, slow scripts), **broken** (blank page or missing player; the report says whether the blocker is to blame), **inconclusive** (captcha, or site unreachable from the test machine). The "Banc d'essai" workflow runs it weekly on Windows and Linux; it can also be started by hand from the Actions tab.

## Contributing

Bug reports and ideas are welcome in the [issues](https://github.com/Ardiiigamer/RustNgo/issues), in English or French. Translation fixes (especially Chinese) are very welcome: the dictionaries are plain JSON files in [`i18n/`](i18n/), keyed by the French text. Read the [contributing guide](CONTRIBUTING.md) before changing code. For a security issue in RustNgo itself, please use a [private report](https://github.com/Ardiiigamer/RustNgo/security/advisories/new).

## License

RustNgo is released under the [MIT license](LICENSE). Third-party components and their licenses are listed in [TIERS.md](TIERS.md). Filter lists are not included in the repository: they are downloaded from their sources and keep their own licenses.

## 中文简介

RustNgo 是一款用 Rust 编写的免费开源浏览器，支持 Windows、Linux 和 Android。它可以拦截广告和跟踪器，翻译漫画扫描图（韩漫、日漫、国漫）、网页和视频字幕，一键将标签页切换为无痕浏览，并通过家中的 Wi-Fi 在手机和电脑之间同步书签、历史记录和阅读进度（不经过任何服务器）。界面支持简体中文、英文和法文，默认跟随系统语言，可在"设置 > 语言"中更改。

下载：[Windows](https://github.com/Ardiiigamer/RustNgo/releases/latest/download/RustNgo-windows-x64.zip) · [Linux](https://github.com/Ardiiigamer/RustNgo/releases/latest/download/RustNgo-linux-amd64.deb) · [Android](https://github.com/Ardiiigamer/RustNgo/releases/latest/download/RustNgo-android.apk)

中文翻译欢迎指正：词典文件位于 [`i18n/zh.json`](i18n/zh.json)。
