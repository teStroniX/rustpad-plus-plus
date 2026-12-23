#!/bin/sh
[ "${GITHUB_ACTIONS:-}" = true ] || exit 2
mkdir -p shots "try/a b"
ditto -x -k dist/*.zip try
app=$(echo "$PWD"/try/*/Rustpad++.app)
data="$HOME/Library/Application Support/Rustpad++"
front() { osascript -e 'tell application "System Events" to get {name of first process whose frontmost is true, name of every window of (first process whose frontmost is true)}'; }
keys() { osascript -e "tell application \"System Events\" to $1"; }
shot() { screencapture -x "shots/$1.png"; }

echo "== TextEdit"
printf 'one two' >"try/a b/control.txt"
open -a TextEdit "try/a b/control.txt"; sleep 6; front
keys 'keystroke "X"'; sleep 1; shot 1-textedit
keys 'keystroke "s" using command down'; sleep 2; cat "try/a b/control.txt"; echo
pkill -x TextEdit; sleep 2

mkdir -p "$data"
printf 'language = "english"\nrestore_session = false\n' >"$data/settings.toml"
printf 'one two' >"try/a b/keys.txt"
echo "== Rustpad++"
open -a "$app" "try/a b/keys.txt"; sleep 6; front; shot 2-open
keys 'keystroke "X"'; sleep 1; shot 3-typed
keys 'key code 124 using option down'; keys 'keystroke "Y"'; sleep 1; shot 4-word
keys 'keystroke "s" using command down'; sleep 2; front; cat "try/a b/keys.txt"; echo; shot 5-saved
echo "== after activating"
osascript -e 'tell application "Rustpad++" to activate'; sleep 1; front
keys 'keystroke "Z"'; sleep 1; shot 6-activated
keys 'keystroke "s" using command down'; sleep 2; cat "try/a b/keys.txt"; echo
keys 'keystroke "Q"'; sleep 1
keys 'keystroke "q" using command down'; sleep 3; shot 7-quit
pgrep -x rustpad && echo "still open"
cat "try/a b/keys.txt"; echo
