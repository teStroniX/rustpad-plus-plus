#!/bin/sh
# Installs Rustpad++ for the current user: ./install.sh
# Removes it, keeping settings and backups: ./install.sh --uninstall
set -eu

bin="$HOME/.local/bin"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
app="$data/applications/rustpad-plus-plus.desktop"
docs="$data/doc/rustpad-plus-plus"
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)

case "${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}" in
tr*) tr=1 ;;
*) tr= ;;
esac
say() { if [ -n "$tr" ]; then echo "$1"; else echo "$2"; fi; }

refresh() {
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database -q "$data/applications" || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -q -t "$data/icons/hicolor" 2>/dev/null || true
    fi
}

case "${1:-}" in
--uninstall)
    rm -f "$bin/rustpad" "$app" "$docs/LICENSE" "$docs/THIRD-PARTY-LICENSES.txt"
    rmdir "$docs" 2>/dev/null || true
    for size in 16 32 64 128 256 512; do
        rm -f "$data/icons/hicolor/${size}x$size/apps/rustpad-plus-plus.png"
    done
    refresh
    say "Rustpad++ kaldırıldı. Ayarlar ve yedekler duruyor." "Rustpad++ was removed. Settings and backups were kept."
    exit
    ;;
"") ;;
*)
    echo "usage: $0 [--uninstall]" >&2
    exit 2
    ;;
esac

mkdir -p "$bin" "$data/applications" "$docs"
# Replacing the file by a rename also works while the program is open.
cp "$here/rustpad" "$bin/.rustpad.new"
chmod 755 "$bin/.rustpad.new"
mv -f "$bin/.rustpad.new" "$bin/rustpad"
cp "$here/LICENSE" "$here/THIRD-PARTY-LICENSES.txt" "$docs/"
for size in 16 32 64 128 256 512; do
    icons="$data/icons/hicolor/${size}x$size/apps"
    mkdir -p "$icons"
    cp "$here/icons/$size.png" "$icons/rustpad-plus-plus.png"
done
# The desktop may not have ~/.local/bin in its PATH, so the entry gets the full path.
awk -v exe="$bin/rustpad" '/^Exec=/ { print "Exec=\"" exe "\" %F"; next } { print }' \
    "$here/rustpad-plus-plus.desktop" >"$app"
refresh
say "Rustpad++ kuruldu: $bin/rustpad" "Rustpad++ was installed: $bin/rustpad"
case ":$PATH:" in
*":$bin:"*) ;;
*) say "Terminalde rustpad yazmak için $bin klasörünü PATH'e ekleyin." "Add $bin to PATH to start it by typing rustpad in a terminal." ;;
esac
