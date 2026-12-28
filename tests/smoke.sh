#!/bin/bash
set -euo pipefail
if [[ ${1-} != inner ]]; then
  cargo build --release --locked
  t=$(mktemp -d)
  trap 'sleep 1; rm -rf -- "$t"' EXIT
  cc tests/ui.c -lX11 -lXtst -o "$t/ui"
  XDG_RUNTIME_DIR="$t" XDG_CONFIG_HOME="$t/config" XDG_STATE_HOME="$t/state" XDG_CACHE_HOME="$t/cache" \
    xvfb-run -a -s '-screen 0 600x640x24' dbus-run-session -- bash "$0" inner
  exit
fi
t=$XDG_RUNTIME_DIR
[[ -x $t/ui && $t == /tmp/tmp.* ]]
export PIPEWIRE_RUNTIME_DIR="$t" PULSE_SERVER="unix:$t/pulse/native" GDK_BACKEND=x11 GSK_RENDERER=cairo GTK_A11Y=none GTK_THEME=Adwaita
export NO_AT_BRIDGE=1
unset WAYLAND_DISPLAY WHALE_CONCERT_START WHALE_CONCERT_SOURCETV
mkdir -p "$XDG_CONFIG_HOME/wireplumber/wireplumber.conf.d"
echo 'wireplumber.profiles = { main = { monitor.alsa = disabled monitor.bluez = disabled monitor.v4l2 = disabled monitor.libcamera = disabled } }' > "$XDG_CONFIG_HOME/wireplumber/wireplumber.conf.d/99-test.conf"
trap 'jobs -pr | xargs -r kill 2>/dev/null || true; wait' EXIT
pipewire >"$t/pw.log" 2>&1 &
sleep .4
wireplumber >"$t/wp.log" 2>&1 &
pipewire-pulse >"$t/pp.log" 2>&1 &
sleep 1
pactl load-module module-null-sink sink_name=test_output
sleep .4
pactl set-default-sink test_output
pactl load-module module-null-sink sink_name=mic_feed
sleep .3
pactl load-module module-remap-source master=mic_feed.monitor source_name=test_mic
sleep .4
pactl set-default-source test_mic
test "$(pactl get-default-sink)" = test_output
if [[ ${WHALE_TEST_FADE:-0} == 1 ]]; then
  python3 tests/fade.py
  exit
fi
ffmpeg -loglevel error -f lavfi -i 'sine=frequency=997:duration=100' "$t/test.wav"
target/release/whale-concert &
app=$!
sleep 2
"$t/ui" 190 491
sleep 1
pactl list short sources
pactl list short sources|grep -q whale_concert_mic
PULSE_PROP='application.process.binary=tf_linux64' parec --latency-msec=40 --client-name='Team Fortress 2' --raw --format=s16le --channels=1 --rate=48000 >"$t/mic" &
pacat --client-name=tf_linux64 --playback --raw </dev/zero &
PULSE_PROP='application.process.binary=steam node.dont-reconnect=true' parec --latency-msec=40 --client-name=steam --stream-name='Capture Stream' --raw --format=s16le --channels=1 --rate=24000 >"$t/game" &
parec --latency-msec=40 --client-name=Unrelated --raw > /dev/null &
sleep 1
cp "$t/test.wav" "$t/next.wav"
cvlc --ignore-config -I dummy --extraintf=dbus --no-one-instance --aout=pulse --play-and-exit "$t/test.wav" "$t/next.wav" >"$t/vlc.log" 2>&1 &
sleep 3
check(){
  pactl -f json list sink-inputs >"$t/players"
  pactl -f json list source-outputs >"$t/recorders"
  python3 tests/check.py "$t" "$1"
}
sleep 2
check active
"$t/ui" 393 314
sleep 1
pactl list short modules|grep Whale_Concert_Monitor
ffmpeg -loglevel error -f lavfi -i 'sine=frequency=433:duration=60' -ar 48000 -f s16le - | pacat --playback --device=mic_feed --rate=48000 --channels=1 &
parec --latency-msec=40 -d test_output.monitor --raw --format=s16le --rate=48000 --channels=1 >"$t/hear" &
hear_pid=$!
"$t/ui" 393 347
sleep 3
pactl list short modules|grep Whale_Concert_Input
python3 tests/mix.py "$t" on
"$t/ui" 29 272
sleep 2
python3 tests/mix.py "$t" voice
"$t/ui" 365 272
"$t/ui" 29 340
sleep 2
python3 tests/mix.py "$t" off
"$t/ui" 393 415
sleep 2
python3 tests/mix.py "$t" off
kill "$hear_pid"
wait "$hear_pid" || true
"$t/ui" 195 491
sleep 1
check off
"$t/ui" 195 491
sleep 1
sleep 2
check active
"$t/ui" 190 272
sleep .5
saved=$(cat "$XDG_CONFIG_HOME/whale-concert/level")
test "$saved" != 85
"$t/ui"
sleep 1
! kill -0 "$app" 2>/dev/null || exit 1
check off
WHALE_CONCERT_START=1 target/release/whale-concert &
app=$!
sleep 2
pactl -f json list sink-inputs | python3 -c 'import json,sys; assert next(i for i in json.load(sys.stdin) if i["properties"].get("media.name")=="Whale_Concert_Music")["volume"]["front-left"]["value_percent"] == sys.argv[1]+"%"' "$saved"
python3 - "$XDG_CONFIG_HOME/whale-concert/volume.sqlite3" "$saved" <<'PYTEST'
import sqlite3, sys
rows = sqlite3.connect(sys.argv[1]).execute(
    "SELECT channel, level_percent, vlc_volume_percent, song, position_ms FROM volume_events ORDER BY id"
).fetchall()
print(rows)
assert [r[0] for r in rows] == ["music", "music", "microphone", "music"]
assert rows[0][1] == rows[2][1] == 0 and rows[-1][1] == int(sys.argv[2])
assert all(r[2] is not None and r[3] == "test.wav" and r[4] > 0 for r in rows)
assert rows[-1][4] > rows[0][4]
PYTEST
"$t/ui"
sleep 1
check off
echo 'Whale Concert smoke test passed'

# Check broadcast through the actual GUI, substituting a local recorder for SSH.
mkdir -p "$t/bin"
cat >"$t/bin/ssh" <<'SCRIPT'
#!/bin/bash
[[ "$*" == *kogasa@kogasa.tf* ]] || exit 1
if [[ "$*" == *source_micspam.track* ]]; then
    exec cat >> "$XDG_RUNTIME_DIR/announced"
fi
if [[ "$*" == *source_micspam.rtv* ]]; then
    cmd="${!#}"
    exec bash -c "${cmd/\~\/Steam\/steamapps\/common\/Team Fortress 2 Dedicated Server\/tf\/addons\/sourcemod\/data/$XDG_RUNTIME_DIR}"
fi
[[ "$*" == *micspam-27015.sock* ]] || exit 1
printf READY
exec cat >> "$XDG_RUNTIME_DIR/broadcast"
SCRIPT
chmod +x "$t/bin/ssh"
PATH="$t/bin:$PATH" WHALE_CONCERT_SOURCETV=1 target/release/whale-concert &
app=$!
sleep 2
test ! -f "$t/broadcast"
"$t/ui" 190 470
sleep 2
test ! -e "$t/announced"
sleep 3
python3 - "$t/announced" <<'PY'
import sys
from pathlib import Path
assert Path(sys.argv[1]).read_text() in ('test.wav\n\ngold\n', 'test\n\ngold\n')
PY
if pactl list short sources | grep -q whale_concert_mic; then exit 1; fi
python3 - "$t/broadcast" <<'PYTEST'
import array, cmath, math, sys
samples = array.array('h', open(sys.argv[1], 'rb').read())[-24000:]
assert len(samples) == 24000
def amplitude(f):
    return sorted(abs(sum(v*cmath.exp(1j*math.tau*f*i/24000) for i,v in enumerate(samples[k:k+2400]))) / 1200 for k in range(0,24000,2400))[5]
print("Broadcast", amplitude(997), amplitude(433))
assert amplitude(997) > 100 and amplitude(433) < 30
PYTEST
# Exercise the real watcher and VLC MPRIS without contacting Kogasa.
rtv_event(){
    printf '%s\n' "$1" >"$t/rtv.tmp"
    mv "$t/rtv.tmp" "$t/source_micspam.rtv"
}
vlc_state(){
    gdbus call --session --dest org.mpris.MediaPlayer2.vlc --object-path /org/mpris/MediaPlayer2 --method org.freedesktop.DBus.Properties.Get org.mpris.MediaPlayer2.Player PlaybackStatus
}
rtv_event "pause 17"
sleep 1
vlc_state | grep Paused
before=$(stat -c %s "$t/broadcast")
rtv_event "join 18"
sleep 1
vlc_state | grep Paused
test "$before" = "$(stat -c %s "$t/broadcast")"
rtv_event "join 17"
sleep 4
vlc_state | grep Playing
test "$before" -lt "$(stat -c %s "$t/broadcast")"
test "$(wc -l <"$t/announced")" -eq 3
gdbus call --session --dest org.mpris.MediaPlayer2.vlc --object-path /org/mpris/MediaPlayer2 --method org.mpris.MediaPlayer2.Player.Next
sleep 2
python3 - "$t/broadcast" <<'PYTEST'
import sys
data = open(sys.argv[1], "rb").read()
marker = bytes([1, 0, 255, 255]) * 240
assert data.count(marker) == 13 and marker * 13 in data
print("PASS one track drain after RTV and VLC next")
PYTEST
rtv_event "pause 19"
sleep 1
vlc_state | grep Paused
"$t/ui" 190 470
sleep 1
rtv_event "join 19"
sleep 1
vlc_state | grep Paused
check off
echo "RTV playback checks passed"
"$t/ui"
sleep 1
check off
echo 'SourceTV broadcast smoke test passed'
