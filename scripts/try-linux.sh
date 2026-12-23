#!/bin/sh
# Installs a package on a build machine, opens a file on a virtual screen, sends a second file to
# the open window, saves a picture to shots/ and uninstalls: scripts/try-linux.sh PACKAGE.tar.gz
set -eu
cd "$(dirname "$0")/.."
sudo apt-get update -q
sudo apt-get install -qy xvfb imagemagick desktop-file-utils libgl1-mesa-dri libegl1 libxkbcommon-x11-0 xdg-utils fonts-noto-core
rm -rf shots try
mkdir -p shots try/home "try/a b"
tar -C try -xzf "$1"
HOME="$PWD/try/home"
RUSTPAD_DATA_DIR="$PWD/try/data"
export HOME RUSTPAD_DATA_DIR
unset XDG_DATA_HOME XDG_CONFIG_HOME
sh try/rustpad-plus-plus-*/install.sh --default
[ "$(xdg-mime query default text/plain)" = rustpad-plus-plus.desktop ]
desktop-file-validate "$HOME/.local/share/applications/rustpad-plus-plus.desktop"
grep '^Exec=' "$HOME/.local/share/applications/rustpad-plus-plus.desktop"
printf 'def merhaba():\n    return "Türkçe: ğüşıöç"\n' >"try/a b/first.py"
printf '{"second": true}\n' >"try/a b/second.json"
exe="$HOME/.local/bin/rustpad"
Xvfb :99 -screen 0 1280x800x24 &
screen=$!
DISPLAY=:99
export DISPLAY
sleep 2
"$exe" "$PWD/try/a b/first.py" &
app=$!
sleep 8
timeout 20 "$exe" "$PWD/try/a b/second.json"
sleep 3
kill -0 "$app"
import -window root shots/linux.png
kill "$app"
kill "$screen"
sh try/rustpad-plus-plus-*/install.sh --uninstall
[ ! -e "$exe" ]
if find "$HOME/.local" -type f -name '*rustpad*' | grep .; then exit 1; fi
