# OrangePi-Media-Player

Tauri + React media center (**Pigeon**) designed for the Orange Pi 4 Pro, integrating with Radarr, Sonarr, and native OS video playback (`mpv` / `vlc` / `ffplay`) outside the webview.

## Video Playback Architecture
- **Current mode (Option B):** Borderless hardware-accelerated `mpv` controlled via JSON IPC (`--input-ipc-server`) with a transparent auto-hiding Pigeon React HUD overlay (timeline scrubbing, play/pause, ±10s skip, volume/mute, audio & subtitle track switching, and automatic SQLite watch-progress sync).
- **Fallback mode (Option A):** If transparent compositing has issues on your Orange Pi 4 Pro display stack, see [PLAYER_FALLBACK.md](./PLAYER_FALLBACK.md) for switching to a pure Pigeon-themed native `mpv` OSD with zero WebView overlay.
