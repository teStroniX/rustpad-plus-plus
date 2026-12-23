#!/bin/sh
# Opens files with a packaged app on a build machine the way Finder does, saves a picture to
# shots/ and quits it: scripts/try-macos.sh PACKAGE.zip
set -eu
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
osascript -e 'quit app "Rustpad++"'
i=0
while pgrep -x rustpad; do
    i=$((i + 1))
    [ "$i" -lt 20 ]
    sleep 1
done
# Both files must be in the saved session.
find "$data" -type f
grep -rl first.py "$data"
grep -rl second.json "$data"
