#!/bin/sh
# Installs Rustpad++ for the current user: ./install.sh
# Also makes it the default app for text and code files, without asking: ./install.sh --default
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

default=ask
case "${1:-}" in
--default) default=yes ;;
--no-default) default=no ;;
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
    echo "usage: $0 [--default | --no-default | --uninstall]" >&2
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

command -v xdg-mime >/dev/null 2>&1 || exit 0
if [ $default = ask ]; then
    # Only a person at a terminal is asked, and not again once it is the default.
    [ -t 0 ] && [ "$(xdg-mime query default text/plain 2>/dev/null)" != rustpad-plus-plus.desktop ] || exit 0
    say "Rustpad++ metin ve kod dosyalarının varsayılan uygulaması olsun mu? (e/h)" \
        "Make Rustpad++ the default app for text and code files? (y/n)"
    read -r answer || answer=
    case "$answer" in
    [eEyY]*) default=yes ;;
    esac
fi
if [ $default = yes ]; then
    # HTML stays with the browser.
    for type in $(sed -n 's/^MimeType=//p' "$app" | tr ';' ' '); do
        [ "$type" = text/html ] || xdg-mime default rustpad-plus-plus.desktop "$type"
    done
    say "Rustpad++ varsayılan uygulama yapıldı." "Rustpad++ is now the default app for these files."
fi
