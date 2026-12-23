#!/bin/sh
# Builds dist/rustpad-plus-plus-VERSION-macos.zip, for Apple silicon and Intel:
# scripts/package-macos.sh VERSION
set -eu
cd "$(dirname "$0")/.."
name="rustpad-plus-plus-$1-macos"
export MACOSX_DEPLOYMENT_TARGET=11.0

rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release --locked -p rp-app --target aarch64-apple-darwin --target x86_64-apple-darwin
rm -rf "stage/$name" stage/icons stage/Rustpad.iconset
app="stage/$name/Rustpad++.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" stage/icons stage/Rustpad.iconset dist
lipo -create -output "$app/Contents/MacOS/rustpad" \
    target/aarch64-apple-darwin/release/rustpad target/x86_64-apple-darwin/release/rustpad
strip -x "$app/Contents/MacOS/rustpad"
sed "s/@VERSION@/$1/g" packaging/macos/Info.plist >"$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"

cargo run -q --locked -p rp-app --example icons -- stage/icons
for size in 16 32 128 256 512; do
    cp "stage/icons/$size.png" "stage/Rustpad.iconset/icon_${size}x$size.png"
    cp "stage/icons/$((size * 2)).png" "stage/Rustpad.iconset/icon_${size}x$size@2x.png"
done
iconutil -c icns -o "$app/Contents/Resources/Rustpad.icns" stage/Rustpad.iconset

cp LICENSE "stage/$name"
python3 scripts/licenses.py "stage/$name/THIRD-PARTY-LICENSES.txt" aarch64-apple-darwin
# Without a paid certificate; Apple silicon does not start programs with no signature at all.
codesign --force --sign - "$app"
codesign --verify --strict "$app"
rm -f "dist/$name.zip"
ditto -c -k --keepParent "stage/$name" "dist/$name.zip"
