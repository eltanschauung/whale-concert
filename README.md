# Whale Concert

Route VLC into Team Fortress 2 voice chat from a small Rust and GTK 4 desktop app. Designed for PipeWire with WirePlumber and pipewire-pulse.

## Play music

1. Launch **Whale Concert** from the application menu and click **Start routing**.
2. Play a track in VLC. Use the PulseAudio output in VLC if the status stays at **Waiting for audio**. All matching VLC streams are routed together.
3. Hold your TF2 push-to-talk key. Allow a moment for the capture stream to connect before playing the part you want to transmit. Use **Mic level** for the virtual microphone and **Hear VLC on this PC** for local monitoring.
4. Release push-to-talk before stopping routing or quitting. Your normal microphone can become audible again when the route is removed.

The app creates a stereo 48 kHz null sink and exposes its monitor as `Whale_Concert_Mic`. It checks for new Pulse-compatible VLC and game streams every 400 ms, including Steam Voice. While TF2 playback is present it also recognizes Steam’s mono 24 kHz Capture Stream. This stream can reject normal device switches, so Whale Concert uses pw-dump and pw-link to connect the virtual mic directly and restore the previous ports on stop. The Steam overlay voice test uses a separate input. It never presses a voice key or requests a change to the system defaults. A newly opened stream may briefly use its original device. Use a hardware mute if you need to guarantee microphone privacy. If your game uses a different stream name or native PipeWire, choose **Whale_Concert_Mic** for its recording stream in KDE's audio mixer while the game is recording. Keep the physical microphone as the system default.

The app remembers original devices for streams it moves. Stop and normal exit restore available devices and remove its temporary modules. If killed forcibly, start routing again to reclaim leftover modules. The app uses no network services.

## Install

Use a current stable Rust toolchain and GTK 4.8 or newer. On Arch Linux the runtime and build tools include gtk4, pkgconf, libpulse, pipewire-audio, pipewire, coreutils, pipewire-pulse, wireplumber, vlc and vlc-plugin-pulse. From this directory run `./install.sh`. This installs the binary in ~/.local/bin and the launcher and icon under the user data directory.

## Verify

Run `cargo test --release --locked` for routing selectors. From the checkout root, `tests/smoke.sh` drives the GTK window under Xvfb on a private PipeWire and D-Bus session. It uses VLC, FFmpeg, a 997 Hz tone and surrogate TF2 and locked Steam recording streams. It checks signal, unrelated recording isolation, local monitor creation, stop, restart and close. It needs Python 3, Xvfb, xauth, a C compiler, X11 and Xtst headers and the PulseAudio command-line utilities. The automated clicks assume Adwaita at normal scale. No game server is contacted.

## Global mic level on KDE Wayland

For the Razer Viper V3 Pro on this desktop, run `./enable-wheel.sh` once as the desktop user. It installs a udev rule using sudo and grants that account read access to the specified mouse interface only. This means other processes under the same user can also read that mouse. Keyboard interfaces are excluded. The app checks for the device every three seconds.

Hold the right mouse button and turn the vertical wheel for five percentage points per notch, even in the background. The listener does not consume the click or wheel, so the focused application can still act on them. To remove access, remove /etc/udev/rules.d/91-whale-concert-mouse.rules, reload udev rules and reconnect the mouse.
