#!/bin/sh
# Builds dist/rustpad-plus-plus-VERSION-linux-x64.tar.gz: scripts/package-linux.sh VERSION
set -eu
cd "$(dirname "$0")/.."
name="rustpad-plus-plus-$1-linux-x64"
target=x86_64-unknown-linux-gnu

cargo build --release --locked -p rp-app --target "$target"
rm -rf "stage/$name"
mkdir -p "stage/$name/icons" dist
cp "target/$target/release/rustpad" LICENSE packaging/linux/install.sh packaging/linux/rustpad-plus-plus.desktop "stage/$name"
strip "stage/$name/rustpad"
chmod 755 "stage/$name/rustpad" "stage/$name/install.sh"
cargo run -q --locked -p rp-app --example icons -- "stage/$name/icons"
rm "stage/$name/icons/1024.png"
python3 scripts/licenses.py "stage/$name/THIRD-PARTY-LICENSES.txt" "$target"
tar -C stage --owner=0 --group=0 -czf "dist/$name.tar.gz" "$name"
