#!/bin/sh
set -eu
cd "$(dirname "$0")"
cargo build --locked --release
data="${XDG_DATA_HOME:-$HOME/.local/share}"
id=io.github.eltanschauung.WhaleConcert
install -Dm755 target/release/whale-concert "$HOME/.local/bin/whale-concert"
install -Dm644 assets/whale-concert.svg "$data/icons/hicolor/scalable/apps/$id.svg"
mkdir -p "$data/applications"
cat > "$data/applications/$id.desktop" <<ENTRY
[Desktop Entry]
Type=Application
Name=Whale Concert
Comment=Route VLC music to a virtual microphone for Team Fortress 2
Icon=$id
Exec="$HOME/.local/bin/whale-concert"
Terminal=false
Categories=AudioVideo;Audio;Mixer;
Keywords=TF2;VLC;PipeWire;Microphone;
StartupNotify=true
ENTRY
