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
# Waits until the file has the wanted text and prints how long it took.
wait_for() {
    python3 - "$1" "$2" <<'P'
import sys, time
start = time.time()
while time.time() - start < 20:
    if open("try/a b/keys.txt").read() == sys.argv[2]:
        print(f"{sys.argv[1]}: saved after {time.time() - start:.2f} s"); break
    time.sleep(0.02)
else:
    print(f"{sys.argv[1]}: NOT SAVED: {open('try/a b/keys.txt').read()!r}")
P
    ps -o %cpu,time -p "$(pgrep -x rustpad)" | tail -1
}
for n in 1 2 3; do
    fresh; open -a "$app" "try/a b/keys.txt"; sleep 6
    keys 'key code 124 using option down'; keys 'keystroke "X"'; keys 'key code 124 using command down'; keys 'keystroke "Y"'; keys 'keystroke "s" using command down'
    wait_for "fast $n" "one XtwoY"
    sleep 5
    keys 'keystroke "Z"'; sleep 3; keys 'keystroke "s" using command down'
    wait_for "slow $n" "one XtwoYZ"
    pkill -x rustpad; sleep 3
done
