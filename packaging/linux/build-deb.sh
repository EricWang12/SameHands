#!/bin/bash
# Builds the programs and packs what people install:
#   target/package/samehands_<version>_<arch>.deb and its .sha256
# Run it on the oldest Ubuntu that it is for (24.04): it works there and on every newer one.
#   sudo apt install build-essential dpkg-dev rustup && rustup toolchain install
set -euo pipefail
cd "$(dirname "$0")/../.."
umask 022

here=packaging/linux
triple=$(rustc -vV | sed -n 's/^host: //p')
arch=$(dpkg --print-architecture)
version=$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)
target=$(realpath -m "${CARGO_TARGET_DIR:-target}")
work=$target/package
root=$work/samehands
rm -rf "$root"
mkdir -p "$root/DEBIAN"

# --- Build. Panic messages must not carry the folders of the computer that built it. ---
cat > "$work/build.toml" <<END
[target.$triple]
rustflags = [
  "--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo",
  "--remap-path-prefix=$PWD=samehands",
]
END
cargo build --release --locked --config "$work/build.toml" \
    -p samehands-daemon -p samehands-cli -p samehands-settings
built=$target/release

# --- Collect. ---
put() { install -D -m "$1" "$2" "$root/$3"; }
put 755 "$built/samehands-settings" usr/bin/samehands-settings
put 755 "$built/samehands" usr/bin/samehands
put 755 "$built/samehandsd" usr/lib/samehands/samehandsd
strip --strip-unneeded "$root"/usr/bin/* "$root"/usr/lib/samehands/*
put 644 $here/samehands.service usr/lib/systemd/user/samehands.service
put 644 $here/70-samehands.rules usr/lib/udev/rules.d/70-samehands.rules
put 644 $here/uinput.conf usr/lib/modules-load.d/samehands.conf
put 644 $here/samehands.desktop usr/share/applications/samehands.desktop
put 644 assets/icon.svg usr/share/icons/hicolor/scalable/apps/samehands.svg
extension=samehands@samehands.github.io
for f in extension.js metadata.json; do
    put 644 "$here/$extension/$f" "usr/share/gnome-shell/extensions/$extension/$f"
done
doc=usr/share/doc/samehands
put 644 docs/linux.md $doc/README.md
put 644 LICENSE-MIT $doc/LICENSE-MIT
put 644 LICENSE-APACHE $doc/LICENSE-APACHE
put 644 CHANGELOG.md $doc/CHANGELOG.md
gzip -9n "$root/$doc/CHANGELOG.md"
day=${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct 2>/dev/null || date +%s)}
gzip -9n > "$root/$doc/changelog.gz" <<END
samehands ($version) stable; urgency=medium

  * What changed is in CHANGELOG.md.gz.

 -- $(sed -n 's/^Maintainer: //p' $here/debian/control)  $(LC_ALL=C date -u -R -d "@$day")
END
cat > "$root/$doc/copyright" <<'END'
Copyright (c) 2026 the Same Hands authors

Same Hands is licensed under the MIT license or the Apache License 2.0, at your option: see LICENSE-MIT
and LICENSE-APACHE in this folder. What it contains from others is in THIRD_PARTY_NOTICES.gz.
END
cargo xtask notices "$triple" "$root/$doc/THIRD_PARTY_NOTICES"
gzip -9n "$root/$doc/THIRD_PARTY_NOTICES"

# --- What it needs: the libraries that the programs name, and in `control` those that they look for. ---
mkdir -p "$work/shlibs/debian"
: > "$work/shlibs/debian/control"
libraries=$(cd "$work/shlibs" && dpkg-shlibdeps -O "$root"/usr/bin/* "$root"/usr/lib/samehands/samehandsd 2>/dev/null)
libraries=${libraries#shlibs:Depends=}
sed "s/@VERSION@/$version/; s/@ARCH@/$arch/; s/@LIBRARIES@/$libraries/" $here/debian/control > "$root/DEBIAN/control"
echo "Installed-Size: $(du -sk --exclude=DEBIAN "$root" | cut -f1)" >> "$root/DEBIAN/control"
for f in postinst prerm postrm; do install -m 755 "$here/debian/$f" "$root/DEBIAN/$f"; done
(cd "$root" && find usr -type f -print0 | sort -z | xargs -0 md5sum) > "$root/DEBIAN/md5sums"

# --- Check what goes out. ---
for f in "$root"/usr/bin/* "$root"/usr/lib/samehands/samehandsd; do
    if grep -qF -e "$HOME/." -e "$PWD" "$f"; then
        echo "$f contains a folder of this computer" >&2
        exit 1
    fi
done
[ "$("$root/usr/bin/samehands" --version)" = "samehands $version" ]

deb=samehands_${version}_$arch.deb
dpkg-deb --root-owner-group --build "$root" "$work/$deb"
(cd "$work" && sha256sum "$deb" > "$deb.sha256")
ls -l "$work/$deb"
