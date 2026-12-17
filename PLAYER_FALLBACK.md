# Native Video Player & Option A Fallback Guide (Orange Pi 4 Pro)

Because the Orange Pi 4 Pro GPU does not reliably accelerate HTML5 `<video>` inside WebKitGTK/Tauri webviews, Pigeon delegates **100% of video decoding and rendering** to a native OS player (`mpv` preferred, with `vlc`/`ffplay` fallbacks) and controls it over `mpv`'s JSON IPC Unix socket (`--input-ipc-server`).

---

## Current Implementation: Option B (Transparent React HUD over `mpv`)

How Option B works:
1. `Pigeon/src-tauri/src/player.rs` launches `mpv` borderless fullscreen with `--fs --no-border --no-osc --hwdec=auto-safe --input-ipc-server=<socket>` and a remote-friendly temporary `input.conf`.
2. `Pigeon/src-tauri/tauri.conf.json` enables `"transparent": true` on the main window.
3. While playing, `Pigeon/src/views/Media/Play.tsx` applies `.hud-transparent`, sets the window always-on-top, listens to live `mpv:state` IPC events (position, duration, pause, volume, audio/subtitle tracks), and renders a Netflix-style auto-hiding React HUD directly over `mpv`.

### Requirements for Option B on Orange Pi 4 Pro
- **Install `mpv`:**
  ```bash
  sudo apt update && sudo apt install -y mpv
  ```
- **Compositor required for window transparency:**
  - On **X11**, an active compositor is required (e.g. XFCE's `xfwm4` with Compositing enabled, or `picom`). Without a compositor, a transparent Tauri window renders solid black over `mpv`.
  - On **Wayland** (e.g. GNOME Mutter), some compositors restrict regular apps from staying above another fullscreen surface (`set_always_on_top`). If `mpv` stays above Pigeon on your compositor, Pigeon's bundled `input.conf` still handles keyboard/remote controls inside `mpv`, or switch to **Option A** below.
- **Hardware decoding tuning:**
  - In Pigeon **Settings → Extra Player Arguments**, you can test Orange Pi flags such as:
    - `--hwdec=auto-safe` *(default)*
    - `--vo=gpu --hwdec=v4l2m2m-copy` or `--vo=drm` *(if running without X11/Wayland)*

---

## Fallback Plan: Option A (Pigeon-Themed Native `mpv` OSD — Zero WebView Overlay)

Switch to **Option A** if Option B shows a black screen over `mpv`, lags when compositing a transparent WebKitGTK window on the Orange Pi 4 Pro GPU, or if your Wayland compositor prevents the HUD window from staying on top.

Option A works identically on **X11 (no compositor needed), Wayland, and bare DRM/KMS** because `mpv` draws both the video and the on-screen controls natively on the GPU while Pigeon still handles library browsing, resume timestamps, and watch-progress sync via IPC.

### Step 1: Disable Transparent Overlay in Pigeon
1. In `Pigeon/src-tauri/tauri.conf.json`, set:
   ```json
   "transparent": false
   ```
2. In `Pigeon/src/views/Media/Play.tsx`:
   - Remove the `setWindowHudMode(true)` call (so Pigeon stays quietly behind `mpv` instead of requesting transparency or `alwaysOnTop`).
   - Show the simple non-transparent "Playing in mpv..." fallback card while `mpv` owns the screen.
3. In `Pigeon/src-tauri/src/player.rs`:
   - Remove `.arg("--no-osc")` (or keep `--no-osc` if using a custom Lua OSD script like `uosc` below).

### Step 2: Style `mpv`'s Built-In OSD to Match Pigeon's Theme
Create `~/.config/mpv/mpv.conf` (and `~/.config/mpv/script-opts/osc.conf`) on the Orange Pi 4 Pro:

**`~/.config/mpv/mpv.conf`**
```ini
fs=yes
border=no
hwdec=auto-safe
keep-open=no
save-position-on-quit=no

# Pigeon dark / amber / hot-pink styling
osd-font="Inter"
osd-font-size=32
osd-color="#F3F2EF"
osd-border-color="#0A0A0D"
osd-border-size=2
osd-bar=yes
osd-bar-align-y=0.88
osd-bar-w=82
osd-bar-h=1.8
osd-duration=2000
```

**`~/.config/mpv/script-opts/osc.conf`** (sleek bottom TV bar, no window buttons)
```ini
layout=bottombar
seekbarstyle=bar
seekbarhightlight=yes
deadzonesize=0.8
hidetimeout=2500
fadeduration=0
showwindowed=no
windowcontrols=no
boxalpha=60
title=${media-title}
```

### Step 3: Map TV Remote / D-Pad Controls (`~/.config/mpv/input.conf`)
Pigeon already generates a temporary `input.conf` on launch, or you can customize `~/.config/mpv/input.conf` directly:

```ini
ESC       quit
BACKSPACE quit
SPACE     cycle pause
ENTER     cycle pause
LEFT      seek -10
RIGHT     seek 10
UP        add volume 5
DOWN      add volume -5
m         cycle mute
a         cycle audio
s         cycle sub
```

### Optional: Modern TV-Style `mpv` UI (`uosc`)
If you want an even richer native `mpv` UI (full track menus, chapter markers, sleek timeline) with zero WebKitGTK overhead, install **[uosc](https://github.com/tomasklajsner/uosc)** into `~/.config/mpv/scripts/` and keep `--no-osc` enabled in `player.rs`.

### What Keeps Working in Option A
Even without the React overlay, `player.rs`'s `--input-ipc-server` loop continues running in the background:
- Automatically resumes from your saved SQLite timestamp (`--start=<seconds>`)
- Saves watch progress every 5 seconds into `pigeon.db`
- Marks movies/episodes completed at the completion threshold
- Returns straight back to Pigeon's detail view when you press `Esc` / `Backspace` or when the video finishes
