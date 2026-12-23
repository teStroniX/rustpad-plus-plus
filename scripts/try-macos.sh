#!/bin/sh
# Opens files with a packaged app on a build machine the way Finder does, saves a picture to
# shots/ and quits it: scripts/try-macos.sh PACKAGE.zip
set -eu
# It deletes the settings and backups of Rustpad++, so it must not run on a computer in use.
[ "${GITHUB_ACTIONS:-}" = true ] || { echo "only for build machines" >&2; exit 2; }
cd "$(dirname "$0")/.."
rm -rf shots try
mkdir -p shots "try/a b"
ditto -x -k "$1" try
app=$(echo "$PWD"/try/*/Rustpad++.app)
lipo -archs "$app/Contents/MacOS/rustpad"
printf 'def merhaba():\n    return "Türkçe: ğüşıöç"\n' >"try/a b/first.py"
printf '{"second": true}\n' >"try/a b/second.json"
data="$HOME/Library/Application Support/Rustpad++"
open -a "$app" "try/a b/first.py"
sleep 10
open -a "$app" "try/a b/second.json"
sleep 5
[ "$(pgrep -x rustpad | wc -l)" -eq 1 ]
screencapture -x shots/macos.png || true
quit_by() {
    osascript -e "$1"
    i=0
    while pgrep -x rustpad; do
        i=$((i + 1))
        [ "$i" -lt 20 ]
        sleep 1
    done
}
quit_by 'quit app "Rustpad++"'
# Both files must be in the saved session.
session="$data/backup/slot-0/session.json"
grep -q first.py "$session"
grep -q second.json "$session"

# With real key presses: typing, moving by word, saving, and Cmd+Q with unsaved text, which must
# ask instead of closing when the session is not kept.
keys() { osascript -e "tell application \"System Events\" to $1"; }
rm -r "$data"
mkdir -p "$data"
printf 'language = "english"\nrestore_session = false\n' >"$data/settings.toml"
printf 'one two' >"try/a b/keys.txt"
open -a "$app" "try/a b/keys.txt"
sleep 6
keys 'key code 124 using option down'
keys 'keystroke "X"'
keys 'key code 124 using command down'
keys 'keystroke "Y"'
keys 'keystroke "s" using command down'
# These machines have no graphics card, so drawing and with it saving can lag behind the keys.
i=0
until [ "$(cat "try/a b/keys.txt")" = "one XtwoY" ]; do
    i=$((i + 1))
    [ "$i" -lt 20 ]
    sleep 1
done
keys 'keystroke "Z"'
sleep 3
keys 'keystroke "q" using command down'
sleep 5
screencapture -x shots/macos-quit.png || true
pgrep -x rustpad
pkill -x rustpad
