#!/bin/sh
# Build on Ubuntu 24.04 amd64 with dpkg-dev and desktop-file-utils.
set -eu
cd "$(dirname "$0")"
version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml)
arch=$(dpkg --print-architecture)
id=io.github.eltanschauung.WhaleConcert
cargo build --release --locked
target=${CARGO_TARGET_DIR:-target}
out="$target/whale-concert_${version}_${arch}.deb"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
pkg=$tmp/package
install -Dm755 "$target/release/whale-concert" "$pkg/usr/bin/whale-concert"
install -Dm644 assets/whale-concert.svg "$pkg/usr/share/icons/hicolor/scalable/apps/$id.svg"
install -Dm644 README.md "$pkg/usr/share/doc/whale-concert/README.md"
entry="$pkg/usr/share/applications/$id.desktop"
mkdir -p "$(dirname "$entry")" "$pkg/DEBIAN" "$tmp/debian"
sed -n '/^\[Desktop Entry\]/,/^ENTRY$/ { /^ENTRY$/d; s|^Exec=.*|Exec=/usr/bin/whale-concert|; p; }' install.sh | sed "s/^Icon=.*/Icon=$id/" >"$entry"
desktop-file-validate "$entry"
printf 'Source: whale-concert\n\nPackage: whale-concert\nArchitecture: any\n' >"$tmp/debian/control"
deps=$(cd "$tmp" && dpkg-shlibdeps -O package/usr/bin/whale-concert)
deps=${deps#shlibs:Depends=}
test -n "$deps"
cat >"$pkg/DEBIAN/control" <<EOF
Package: whale-concert
Version: $version
Architecture: $arch
Maintainer: eltanschauung <eltanschauung@users.noreply.github.com>
Section: sound
Priority: optional
Depends: $deps, librsvg2-common, pipewire, pipewire-bin, pipewire-pulse, wireplumber, pulseaudio-utils, vlc, vlc-plugin-base, coreutils
Recommends: openssh-client, ffmpeg
Description: Route VLC to Team Fortress 2 voice chat
 Mix music and a microphone with independent gain controls on PipeWire.
EOF
dpkg-deb --root-owner-group --build "$pkg" "$out"
