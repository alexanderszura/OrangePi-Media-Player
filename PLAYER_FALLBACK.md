# Native Video Player Architecture & Orange Pi 4 Pro Guide

Because the Orange Pi 4 Pro GPU does not reliably accelerate HTML5 `<video>` inside WebKitGTK/Tauri webviews, Pigeon delegates **100% of video decoding and rendering** to a native OS player (`mpv` preferred, with `vlc`/`ffplay` fallbacks) and syncs playback over `mpv`'s JSON IPC Unix socket (`--input-ipc-server`).

---

## Active Implementation: Option A (Native Pigeon-Styled `mpv` OSD + Keyboard/Remote Controls)

Option A is now the active implementation because Wayland compositors (and non-composited X11 sessions on SBCs) isolate window z-order and keyboard focus between separate top-level processes, causing a transparent Tauri HUD window and fullscreen `mpv` to fight over focus.

With Option A, **one native fullscreen `mpv` window** handles both hardware-decoded video and all on-screen controls, while Pigeon drives resume timestamps and live SQLite progress sync over IPC:

- **Built-in Pigeon `mpv` flags (`Pigeon/src-tauri/src/player.rs`):**
  - `--fs --no-border --keep-open=no --save-position-on-quit=no --hwdec=auto-safe`
  - Sleek bottom-bar OSC (`osc-layout=bottombar`, no window chrome, auto-hiding) + dark/light OSD bar (`--osd-bar=yes`).
- **Built-in Keyboard / Remote Controls (bundled automatically via temporary `input.conf`):**
  - `Left` / `Right` (or `J` / `L`): Seek `-10s` / `+10s` with on-screen progress bar
  - `Shift+Left` / `Shift+Right`: Seek `-1m` / `+1m`
  - `Space` / `Enter` / `P` / `K`: Play / Pause
  - `Up` / `Down`: Volume `+5%` / `-5%`
  - `M`: Mute
  - `A`: Cycle Audio track
  - `S` / `V`: Cycle Subtitles / Toggle subtitle visibility
  - `O` / `Tab`: Show on-screen progress bar & timestamp
  - `Esc` / `Backspace` / `Q`: Exit `mpv` and return immediately to Pigeon

---

## Optional Enhancements & Orange Pi 4 Pro Tuning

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
