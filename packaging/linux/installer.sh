#!/bin/sh
# Installe RustNgo pour ton compte (sans droits administrateur) :
#   ~/.local/share/RustNgo/app/RustNgo + entrée dans le menu des applications.
set -e
here="$(cd "$(dirname "$0")" && pwd)"
dest="${XDG_DATA_HOME:-$HOME/.local/share}/RustNgo/app"
if ! ldconfig -p 2>/dev/null | grep -q "libwebkit2gtk-4.1.so.0"; then
  echo "RustNgo a besoin de WebKitGTK 4.1. Installe-le d'abord :"
  echo "  Ubuntu / Debian / Mint : sudo apt install libwebkit2gtk-4.1-0"
  echo "  Fedora                 : sudo dnf install webkit2gtk4.1"
  echo "  Arch / Manjaro         : sudo pacman -S webkit2gtk-4.1"
  exit 1
fi
mkdir -p "$dest"
cp "$here/RustNgo" "$dest/RustNgo"
chmod 755 "$dest/RustNgo"
"$dest/RustNgo" --register
echo "RustNgo est installé dans $dest"
echo "Lance-le depuis le menu des applications, ou avec : $dest/RustNgo"
