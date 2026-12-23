#!/bin/sh
[ "${GITHUB_ACTIONS:-}" = true ] || exit 2
mkdir -p shots "try/a b"
ditto -x -k dist/*.zip try
app=$(echo "$PWD"/try/*/Rustpad++.app)
data="$HOME/Library/Application Support/Rustpad++"
front() { osascript -e 'tell application "System Events" to get {name of first process whose frontmost is true, name of every window of (first process whose frontmost is true)}'; }
keys() { osascript -e "tell application \"System Events\" to $1"; }
shot() { screencapture -x "shots/$1.png"; }
stop() { osascript -e 'quit app "Rustpad++"'; i=0; while pgrep -x rustpad >/dev/null && [ $i -lt 20 ]; do i=$((i+1)); sleep 1; done; pkill -x rustpad; }
fresh() { rm -rf "$data"; mkdir -p "$data"; printf 'language = "english"\nrestore_session = false\n' >"$data/settings.toml"; printf 'one two' >"try/a b/keys.txt"; }
result() { sleep 2; echo "$1: $(cat "try/a b/keys.txt")"; front; shot "$1"; keys 'keystroke "s" using command down'; pkill -x rustpad; sleep 2; }

echo "== A: exactly as in try-macos.sh"
open -a "$app" "try/a b/keys.txt"; sleep 10; stop
fresh; open -a "$app" "try/a b/keys.txt"; sleep 6; front; shot A-open
keys 'key code 124 using option down'; keys 'keystroke "X"'; keys 'key code 124 using command down'; keys 'keystroke "Y"'; keys 'keystroke "s" using command down'
result A
echo "== B: the same after a pause"
sleep 10; fresh; open -a "$app" "try/a b/keys.txt"; sleep 6; front; shot B-open
keys 'key code 124 using option down'; keys 'keystroke "X"'; keys 'key code 124 using command down'; keys 'keystroke "Y"'; keys 'keystroke "s" using command down'
result B
echo "== C: right after quitting, slow keys"
open -a "$app" "try/a b/keys.txt"; sleep 6; stop
fresh; open -a "$app" "try/a b/keys.txt"; sleep 6; front
for k in 'key code 124 using option down' 'keystroke "X"' 'key code 124 using command down' 'keystroke "Y"' 'keystroke "s" using command down'; do keys "$k"; sleep 1; done
result C
echo "== D: no arrow with command"
sleep 5; fresh; open -a "$app" "try/a b/keys.txt"; sleep 6; front
keys 'keystroke "X"'; keys 'keystroke "Y"'; keys 'keystroke "s" using command down'
result D
