# Whale Concert

Route VLC into Team Fortress 2 voice chat from a small Rust and GTK 4 desktop app. Designed for PipeWire with WirePlumber and pipewire-pulse.

## Play music

1. Launch **Whale Concert** from the application menu and click **Start routing**.
2. Play a track in VLC. Use the PulseAudio output in VLC if the status stays at **Waiting for audio**. All matching VLC streams are routed together.
3. Hold your TF2 push-to-talk key. Allow a moment for the capture stream to connect before playing the part you want to transmit. Use **Mic level** for the virtual microphone and **Hear VLC on this PC** for local monitoring.
4. Release push-to-talk before stopping routing or quitting. Your normal microphone can become audible again when the route is removed.

Turn on **Enable Mic** to mix the system default input with VLC. The switch starts off on each launch and follows changes to the default input while enabled. **Hear VLC on this PC** monitors music alone. **Mic Level (Music)** and **Mic Level (Microphone)** adjust the two signals independently. Both settings persist, and the keyboard shortcuts always adjust music.

The app mixes audio on a separate stereo 48 kHz null sink and exposes its monitor as `Whale_Concert_Mic`. It checks for new Pulse-compatible VLC and game streams every 400 ms, including Steam Voice. While TF2 playback is present it also recognizes Steam’s mono 24 kHz Capture Stream. This stream can reject normal device switches, so Whale Concert uses pw-dump and pw-link to connect the virtual mic directly and restore the previous ports on stop. The Steam overlay voice test uses a separate input. It never presses a voice key or requests a change to the system defaults. A newly opened stream may briefly use its original device. Use a hardware mute if you need to guarantee microphone privacy. If your game uses a different stream name or native PipeWire, choose **Whale_Concert_Mic** for its recording stream in KDE's audio mixer while the game is recording. Keep the physical microphone as the system default.

The app remembers original devices for streams it moves. Stop and normal exit restore available devices and remove its temporary modules. If killed forcibly, start routing again to reclaim leftover modules. Ordinary routing stays local.

## Kogasa SourceTV

Join Kogasa, select **Broadcast VLC via Kogasa SourceTV** and click **Start broadcast**. VLC music goes to eligible players without push-to-talk. Your regular TF2 microphone stays separate. Disable **Hear VLC on this PC** to monitor only the in-game audio. Click **Stop broadcast** when done, even if you leave the game. The desktop connection is independent of the game session.

When an RTV selects a map, Whale Concert closes the broadcast stream and pauses the playing VLC track. The window shows **PAUSED** and **Cancel auto-resume**. The server watches for the configured publisher joining RED or BLU within 120 seconds. A matching join reopens audio before resuming the same track. Changing tracks, resuming VLC yourself, cancelling, closing the app or timing out ends the wait. A previously paused player stays paused. Ordinary end-of-map votes and votes to extend or stay do not trigger this. The control connection uses a second SSH session and reads the server's SourceMod data file `source_micspam.rtv` for new events only.

During a SourceTV broadcast, Whale Concert reads VLC metadata over MPRIS. After three seconds of continuous playback it sends the title, optional artist and a MoreColors name for a chat announcement. Whale Concert averages visible cover pixels and chooses the closest RGB entry in the server palette. It reads cached VLC artwork or uses FFmpeg to extract a local embedded cover. Missing or unreadable art falls back to gold. Artwork stays local. Tracks skipped sooner are ignored. If a local file lacks a title, its filename without the extension is used. Local routing never sends announcements.

This optional mode requires an existing authorized SSH key and verified host for kogasa@kogasa.tf, Python 3 on the host and the Source Micspam plugin with its extension. It sends mono 24 kHz signed PCM from the music mix via SSH to the private socket for port 27015. The destination indicator confirms transport only. In TF2, run `sm_sourcemic` to check delivery, or type `mute` or `!mute` in chat for a personal 12-hour toggle. Set `WHALE_CONCERT_SOURCETV=1` to preselect this mode without starting a broadcast.

Song changes detected through VLC insert a short break in SourceTV voice
delivery so client buffers can drain. The broadcast keeps 300 ms of audio
for track detection, then recovers the added gap gradually. Local monitoring
is unaffected. This requires Source Micspam 1.4 or newer on the server.

## Install on Ubuntu 24.04 or Linux Mint 22 (x86-64)

Download the Debian package and SHA256SUMS from the [latest release](https://github.com/eltanschauung/whale-concert/releases/latest). In the download directory run

```sh
sha256sum --check SHA256SUMS
sudo apt install ./whale-concert_0.1.0_amd64.deb
```

Open **Whale Concert** from the application menu or run `/usr/bin/whale-concert`. Use the distribution's VLC package so the app can find the PulseAudio output and MPRIS controls. The package requires the PipeWire desktop audio stack. If APT proposes removing your existing audio server, cancel and review the proposed changes. Sign out and back in if the audio stack was just installed.

An older per-user install from `install.sh` can take precedence. Move its launcher from `~/.local/share/applications/io.github.eltanschauung.WhaleConcert.desktop` and binary from `~/.local/bin/whale-concert` aside if switching to the package. Settings and history stay under `~/.config/whale-concert`.

Use the on-screen controls outside KDE Plasma. Kogasa broadcast is optional and requires separate authorization. Local routing needs no SSH credentials. Remove the package with `sudo apt remove whale-concert`.

## Build the Debian package

On Ubuntu 24.04, install a current stable Rust toolchain, then run

```sh
sudo apt install build-essential pkg-config libgtk-4-dev libsqlite3-dev dpkg-dev desktop-file-utils
./package-deb.sh
```

Find the package in `target/`.

## Install from source

Use a current stable Rust toolchain and GTK 4.8 or newer. On Arch Linux the runtime and build tools include gtk4, pkgconf, libpulse, pipewire-audio, pipewire, coreutils, pipewire-pulse, wireplumber, vlc and vlc-plugin-pulse. From this directory run `./install.sh`. This installs the binary in ~/.local/bin and the launcher and icon under the user data directory.

## Verify

Run `cargo test --release --locked` for routing selectors. From the checkout root, `tests/smoke.sh` drives the GTK window under Xvfb on a private PipeWire and D-Bus session. It uses VLC, FFmpeg, a 997 Hz tone and surrogate TF2 and locked Steam recording streams. It checks signal, unrelated recording isolation, local monitor creation, stop, restart and close. It needs Python 3, Xvfb, xauth, a C compiler, X11 and Xtst headers and the PulseAudio command-line utilities. The broadcast test replaces SSH with a local recorder and checks that the music is present while the microphone tone stays out. The automated clicks assume Adwaita at normal scale. No game server is contacted.

## Mic level

On KDE Plasma, hold Ctrl and press = to raise Mic level or - to lower it. Each press changes the music target by five percentage points. During routing the sound fades to the target over one second. Each additional press during a fade adds one second to its deadline and changes the target by another five points in the chosen direction. The slider and rounded percentage follow the fade. Drag it to override the fade. Shortcuts can be reassigned in System Settings → Shortcuts → Whale Concert. They may take precedence over zoom shortcuts in other apps. No special mouse permissions are required.

The app saves music and microphone levels in `level` and `microphone` under `$XDG_CONFIG_HOME/whale-concert` (normally `~/.config/whale-concert`). Each defaults to 85%. Routing stays off at startup unless explicitly requested with WHALE_CONCERT_START.

If you previously installed the Razer mouse rule, remove /etc/udev/rules.d/91-whale-concert-mouse.rules, reload udev rules and reconnect the mouse. This version never reads mouse events.


## Local volume history

Each Whale Concert slider or shortcut change adds a row to `volume_events` in `volume.sqlite3` beside the saved levels. Rows include Unix time in milliseconds, channel, new percentage, VLC volume percentage, title, artist and track position in milliseconds. VLC information comes from the primary VLC MPRIS instance. Missing values are NULL. Changes made in VLC itself do not create events. The database is local and has no automatic expiration.

Run `WHALE_TEST_FADE=1 bash tests/smoke.sh` with Python GObject bindings installed to simulate KDE shortcut presses in an isolated session and check PipeWire volume and history.
