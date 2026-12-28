#!/bin/bash
# Builds the programs and puts them into an app: target/package/Same Hands.app
# For the Mac that it runs on; it needs Apple's command line tools and rustup.
#   packaging/mac/build-app.sh [the name of a certificate for code signing]
# Without a certificate the Mac takes every build for another app, so each has to be allowed again. How to make
# one is in docs/mac.md.
set -euo pipefail
cd "$(dirname "$0")/../.."
umask 022

sign=${1:--}
# The first one with System Settings, where the user allows it.
oldest=13.0
export MACOSX_DEPLOYMENT_TARGET=$oldest
version=$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)
work=${CARGO_TARGET_DIR:-target}/package
app="$work/Same Hands.app"

cargo build --release --locked -p samehands-daemon -p samehands-cli -p samehands-settings
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
sed "s/@VERSION@/$version/; s/@OLDEST@/$oldest/" packaging/mac/Info.plist > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
cp assets/samehands.icns "$app/Contents/Resources/samehands.icns"
cp LICENSE-MIT LICENSE-APACHE "$app/Contents/Resources/"

# What is inside comes first: the signature of the app covers it.
for program in samehandsd samehands; do
    cp "${CARGO_TARGET_DIR:-target}/release/$program" "$app/Contents/MacOS/$program"
    codesign --force --sign "$sign" --identifier "io.github.samehands.$program" "$app/Contents/MacOS/$program"
done
cp "${CARGO_TARGET_DIR:-target}/release/samehands-settings" "$app/Contents/MacOS/samehands-settings"
codesign --force --sign "$sign" "$app"
codesign --verify --deep --strict --verbose=2 "$app"
[ "$("$app/Contents/MacOS/samehands" --version)" = "samehands $version" ]
echo "$app"
