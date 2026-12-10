RustNgo for Linux
=================

A light browser with a built-in ad blocker (WebKitGTK engine).
The interface is in English, French or Chinese: RustNgo follows the system language
(Settings > Language to change it).

Install
-------
1. You need WebKitGTK 4.1 (already there on most recent GNOME desktops):
     Ubuntu 22.04+ / Debian 12+ / Mint 21+ : sudo apt install libwebkit2gtk-4.1-0
     Fedora                                : sudo dnf install webkit2gtk4.1
     Arch / Manjaro                        : sudo pacman -S webkit2gtk-4.1
2. In this folder, run:  ./installer.sh
   RustNgo is copied to ~/.local/share/RustNgo/app and added to the applications menu.

Updates
-------
RustNgo checks for new versions on GitHub, verifies their SHA-256 checksum and installs
them on restart, like on Windows.

Differences from the Windows version
------------------------------------
- Ad blocking uses WebKit content blockers (same lists as on Windows, compiled on first
  launch), the local network filter and hiding of ad slots.
- Scan translation reads the text in images with Tesseract:
    sudo apt install tesseract-ocr tesseract-ocr-kor tesseract-ocr-jpn tesseract-ocr-chi-sim
- Read aloud: sudo apt install espeak-ng
- Chinese interface: sudo apt install fonts-noto-cjk (if characters show up as boxes)
- Windows-only tools (power plans, Game Mode, restore points) are not available.
- Downloads can't be paused.

Data: ~/.config/RustNgo (settings) and ~/.local/share/RustNgo (history, cache),
private to your account.

MIT licence — source code: https://github.com/Ardiiigamer/RustNgo
