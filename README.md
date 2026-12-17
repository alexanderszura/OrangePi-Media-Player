# OrangePi-Media-Player

Tauri + React media center (**Pigeon**) designed for the Orange Pi 4 Pro, integrating with Radarr, Sonarr, qBittorrent (live progress API), and native OS video playback (`mpv` / `vlc` / `ffplay`) outside the webview.

## Quick Setup
Run `./setup.sh` to install `mpv`, Docker, and the full Radarr/Sonarr/Prowlarr/qBittorrent stack, then follow [setup.readme](./setup.readme) for the remaining manual steps.

## Video Playback Architecture (Option A — Active)
- Pigeon launches borderless fullscreen **`mpv`** with Pigeon-styled bottom-bar OSC/OSD and built-in keyboard & TV-remote keybindings (`Left`/`Right` ±10s, `Shift+Left`/`Right` ±1m, `Space`/`Enter` play/pause, `Up`/`Down` volume, `A` audio, `S` subtitles, `O` progress bar, `Esc`/`Backspace`/`Q` return to Pigeon).
- Pigeon stays connected over `mpv`'s JSON IPC socket (`--input-ipc-server`) to automatically sync watch progress into SQLite (`pigeon.db`) and resume where you left off.
- Works identically across **Wayland, X11 (with or without a compositor), and bare DRM/KMS** on the Orange Pi 4 Pro with zero window-focus conflicts. See [PLAYER_FALLBACK.md](./PLAYER_FALLBACK.md) for Orange Pi hardware-decoding flags and optional `uosc` customization.
