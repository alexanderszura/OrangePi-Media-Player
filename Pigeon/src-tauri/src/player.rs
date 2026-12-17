use crate::database::{load_app_config, save_watch_progress_conn, Database};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerKind {
    Mpv,
    Vlc,
    Ffplay,
    Custom,
}

#[derive(Debug, Clone)]
pub struct DetectedPlayer {
    pub kind: PlayerKind,
    pub binary: String,
}

impl DetectedPlayer {
    pub fn kind_label(&self) -> &'static str {
        match self.kind {
            PlayerKind::Mpv => "mpv",
            PlayerKind::Vlc => "VLC",
            PlayerKind::Ffplay => "ffplay",
            PlayerKind::Custom => "custom player",
        }
    }
}

struct ActiveSession {
    stop_flag: Arc<AtomicBool>,
    ipc_socket: Option<PathBuf>,
}

#[derive(Default)]
pub struct ActivePlayer {
    session: Mutex<Option<ActiveSession>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayLocalMediaRequest {
    pub media_id: i64,
    pub media_type: String,
    pub season: Option<i64>,
    pub episode: Option<i64>,
    pub file_path: String,
    pub start_time: Option<i64>,
    pub title: Option<String>,
    pub release_date: Option<String>,
    pub poster_path: Option<String>,
    pub backdrop_path: Option<String>,
    #[serde(default)]
    pub stream_hash: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlaybackResult {
    pub completed: bool,
    pub time_watched: i64,
    pub total_time: i64,
    pub player_used: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MediaTrack {
    pub id: i64,
    pub label: String,
    pub lang: Option<String>,
    pub selected: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlayerStateEvent {
    pub playing: bool,
    pub paused: bool,
    pub time_pos: f64,
    pub duration: f64,
    pub volume: f64,
    pub muted: bool,
    pub audio_tracks: Vec<MediaTrack>,
    pub subtitle_tracks: Vec<MediaTrack>,
    pub current_aid: Option<i64>,
    pub current_sid: Option<i64>,
    pub player_used: String,
    pub ipc_connected: bool,
}

fn find_in_path(binary: &str) -> Option<String> {
    let candidate_path = Path::new(binary);
    if candidate_path.components().count() > 1 {
        if candidate_path.is_file() {
            return Some(binary.to_string());
        }
        return None;
    }

    if let Some(paths) = env::var_os("PATH") {
        for dir in env::split_paths(&paths) {
            let full = dir.join(binary);
            if full.is_file() {
                return Some(full.to_string_lossy().to_string());
            }
            #[cfg(windows)]
            {
                let exe = dir.join(format!("{binary}.exe"));
                if exe.is_file() {
                    return Some(exe.to_string_lossy().to_string());
                }
            }
        }
    }

    #[cfg(unix)]
    {
        for fallback_dir in ["/usr/bin", "/usr/local/bin", "/snap/bin"] {
            let full = Path::new(fallback_dir).join(binary);
            if full.is_file() {
                return Some(full.to_string_lossy().to_string());
            }
        }
    }

    None
}

fn classify_binary(binary: &str) -> PlayerKind {
    let name = Path::new(binary)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(binary)
        .to_ascii_lowercase();

    if name == "mpv" {
        PlayerKind::Mpv
    } else if name == "vlc" || name == "cvlc" {
        PlayerKind::Vlc
    } else if name == "ffplay" {
        PlayerKind::Ffplay
    } else {
        PlayerKind::Custom
    }
}

pub fn detect_player(configured: &str) -> Option<DetectedPlayer> {
    let trimmed = configured.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        for (name, kind) in [
            ("mpv", PlayerKind::Mpv),
            ("vlc", PlayerKind::Vlc),
            ("ffplay", PlayerKind::Ffplay),
        ] {
            if let Some(binary) = find_in_path(name) {
                return Some(DetectedPlayer { kind, binary });
            }
        }
        return None;
    }

    let binary = find_in_path(trimmed)?;
    let kind = classify_binary(&binary);
    Some(DetectedPlayer { kind, binary })
}

#[cfg(unix)]
fn mpv_ipc_command(socket_path: &Path, command: Value) -> Result<Option<Value>, String> {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;

    let mut stream = UnixStream::connect(socket_path)
        .map_err(|e| format!("Failed to connect to mpv IPC: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(350)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(350)));

    let payload = format!(
        "{}\n",
        json!({
            "command": command,
            "request_id": 1
        })
    );
    stream
        .write_all(payload.as_bytes())
        .map_err(|e| format!("Failed to write mpv IPC command: {e}"))?;

    let mut reader = BufReader::new(stream);
    for _ in 0..10 {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {
                if let Ok(val) = serde_json::from_str::<Value>(&line) {
                    if val.get("request_id").and_then(|v| v.as_i64()) == Some(1) {
                        if val.get("error").and_then(|v| v.as_str()) == Some("success") {
                            return Ok(val.get("data").cloned());
                        }
                        return Ok(None);
                    }
                }
            }
            Err(_) => break,
        }
    }
    Ok(None)
}

#[cfg(not(unix))]
fn mpv_ipc_command(_socket_path: &Path, _command: Value) -> Result<Option<Value>, String> {
    Err("mpv IPC control is only supported on Unix systems.".to_string())
}

fn send_active_mpv_command(
    active: &tauri::State<'_, ActivePlayer>,
    command: Value,
) -> Result<(), String> {
    let socket = {
        let guard = active.session.lock().map_err(|e| e.to_string())?;
        guard.as_ref().and_then(|s| s.ipc_socket.clone())
    };

    let Some(sock) = socket else {
        return Err("No active mpv IPC session.".to_string());
    };

    mpv_ipc_command(&sock, command).map(|_| ())
}

#[tauri::command]
pub fn stop_external_player(active: tauri::State<'_, ActivePlayer>) -> Result<(), String> {
    let (flag, sock) = {
        let guard = active.session.lock().map_err(|e| e.to_string())?;
        (
            guard.as_ref().map(|s| s.stop_flag.clone()),
            guard.as_ref().and_then(|s| s.ipc_socket.clone()),
        )
    };

    if let Some(socket) = sock {
        let _ = mpv_ipc_command(&socket, json!(["quit"]));
    }
    if let Some(f) = flag {
        f.store(true, Ordering::SeqCst);
    }
    Ok(())
}

#[tauri::command]
pub fn mpv_toggle_pause(active: tauri::State<'_, ActivePlayer>) -> Result<(), String> {
    send_active_mpv_command(&active, json!(["cycle", "pause"]))
}

#[tauri::command]
pub fn mpv_seek(
    active: tauri::State<'_, ActivePlayer>,
    seconds: f64,
    mode: Option<String>,
) -> Result<(), String> {
    let seek_mode = mode.unwrap_or_else(|| "relative".to_string());
    send_active_mpv_command(&active, json!(["seek", seconds, seek_mode]))
}

#[tauri::command]
pub fn mpv_set_volume(active: tauri::State<'_, ActivePlayer>, volume: f64) -> Result<(), String> {
    let clamped = volume.clamp(0.0, 150.0);
    send_active_mpv_command(&active, json!(["set_property", "volume", clamped]))
}

#[tauri::command]
pub fn mpv_toggle_mute(active: tauri::State<'_, ActivePlayer>) -> Result<(), String> {
    send_active_mpv_command(&active, json!(["cycle", "mute"]))
}

#[tauri::command]
pub fn mpv_set_audio_track(active: tauri::State<'_, ActivePlayer>, id: i64) -> Result<(), String> {
    send_active_mpv_command(&active, json!(["set_property", "aid", id]))
}

#[tauri::command]
pub fn mpv_set_subtitle_track(
    active: tauri::State<'_, ActivePlayer>,
    id: Option<i64>,
) -> Result<(), String> {
    match id {
        Some(track_id) => send_active_mpv_command(&active, json!(["set_property", "sid", track_id])),
        None => send_active_mpv_command(&active, json!(["set_property", "sid", "no"])),
    }
}

fn compute_saved_position(current_time: f64, duration: f64) -> (i64, i64, bool) {
    if duration <= 0.0 {
        return (current_time.max(0.0).floor() as i64, 0, false);
    }

    let completion_threshold = duration - (duration * 0.08).clamp(150.0, 480.0);
    let completed = current_time >= completion_threshold;
    let saved = if completed {
        duration.round() as i64
    } else {
        current_time.max(0.0).floor() as i64
    };

    (saved, duration.round() as i64, completed)
}

fn persist_progress(
    app: &AppHandle,
    req: &PlayLocalMediaRequest,
    time_watched: i64,
    total_time: i64,
) {
    if total_time <= 0 {
        return;
    }
    let db = app.state::<Database>();
    if let Ok(conn) = db.0.lock() {
        let _ = save_watch_progress_conn(
            &conn,
            req.media_id,
            &req.media_type,
            req.season,
            req.episode,
            time_watched,
            total_time,
            req.title.as_deref(),
            req.release_date.as_deref(),
            req.poster_path.as_deref(),
            req.backdrop_path.as_deref(),
        );
    };
}

#[cfg(unix)]
fn parse_tracks(val: &Value) -> (Vec<MediaTrack>, Vec<MediaTrack>, Option<i64>, Option<i64>) {
    let mut audio = Vec::new();
    let mut subs = Vec::new();
    let mut current_aid = None;
    let mut current_sid = None;

    if let Some(arr) = val.as_array() {
        for item in arr {
            let kind = item.get("type").and_then(|v| v.as_str()).unwrap_or("");
            let Some(id) = item.get("id").and_then(|v| v.as_i64()) else {
                continue;
            };
            let selected = item
                .get("selected")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let lang = item
                .get("lang")
                .and_then(|v| v.as_str())
                .map(ToOwned::to_owned);
            let title = item
                .get("title")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty());

            let label = match (title, lang.as_deref()) {
                (Some(t), Some(l)) => format!("{t} ({})", l.to_uppercase()),
                (Some(t), None) => t.to_string(),
                (None, Some(l)) => format!("Track {id} ({})", l.to_uppercase()),
                (None, None) => format!("Track {id}"),
            };

            let track = MediaTrack {
                id,
                label,
                lang,
                selected,
            };

            match kind {
                "audio" => {
                    if selected {
                        current_aid = Some(id);
                    }
                    audio.push(track);
                }
                "sub" => {
                    if selected {
                        current_sid = Some(id);
                    }
                    subs.push(track);
                }
                _ => {}
            }
        }
    }

    (audio, subs, current_aid, current_sid)
}

#[cfg(unix)]
fn write_pigeon_mpv_input_conf() -> Option<PathBuf> {
    let conf_path = env::temp_dir().join(format!("pigeon-mpv-input-{}.conf", std::process::id()));
    let content = "\
ESC quit
BACKSPACE quit
q quit
SPACE osd-msg cycle pause
ENTER osd-msg cycle pause
p osd-msg cycle pause
k osd-msg cycle pause
LEFT osd-msg-bar seek -10
RIGHT osd-msg-bar seek 10
Shift+LEFT osd-msg-bar seek -60
Shift+RIGHT osd-msg-bar seek 60
j osd-msg-bar seek -10
l osd-msg-bar seek 10
UP osd-msg-bar add volume 5
DOWN osd-msg-bar add volume -5
m osd-msg cycle mute
a osd-msg cycle audio
s osd-msg cycle sub
v osd-msg cycle sub-visibility
o show-progress
TAB show-progress
";
    fs::write(&conf_path, content).ok()?;
    Some(conf_path)
}

fn wait_for_player(
    app: &AppHandle,
    req: &PlayLocalMediaRequest,
    mut child: Child,
    ipc_socket: Option<PathBuf>,
    input_conf: Option<PathBuf>,
    stop_flag: Arc<AtomicBool>,
    player_label: String,
) -> Result<PlaybackResult, String> {
    let mut last_time: f64 = req.start_time.unwrap_or(0).max(0) as f64;
    let mut last_duration: f64 = 0.0;
    let mut last_saved_time: f64 = last_time;
    let mut last_paused = false;
    let mut last_volume: f64 = 100.0;
    let mut last_muted = false;
    let mut audio_tracks: Vec<MediaTrack> = Vec::new();
    let mut subtitle_tracks: Vec<MediaTrack> = Vec::new();
    let mut current_aid: Option<i64> = None;
    let mut current_sid: Option<i64> = None;
    let mut tick: u64 = 0;

    loop {
        if stop_flag.load(Ordering::SeqCst) {
            if let Some(ref sock) = ipc_socket {
                let _ = mpv_ipc_command(sock, json!(["quit"]));
                thread::sleep(Duration::from_millis(200));
            }
            let _ = child.kill();
            let _ = child.wait();
            break;
        }

        match child.try_wait() {
            Ok(Some(_status)) => break,
            Ok(None) => {
                let mut ipc_connected = false;
                #[cfg(unix)]
                if let Some(ref sock) = ipc_socket {
                    if sock.exists() {
                        if let Ok(Some(pos)) =
                            mpv_ipc_command(sock, json!(["get_property", "time-pos"]))
                        {
                            if let Some(v) = pos.as_f64() {
                                last_time = v;
                                ipc_connected = true;
                            }
                        }
                        if let Ok(Some(dur)) =
                            mpv_ipc_command(sock, json!(["get_property", "duration"]))
                        {
                            if let Some(v) = dur.as_f64() {
                                if v > 0.0 {
                                    last_duration = v;
                                }
                            }
                        }
                        if let Ok(Some(p)) =
                            mpv_ipc_command(sock, json!(["get_property", "pause"]))
                        {
                            if let Some(b) = p.as_bool() {
                                last_paused = b;
                                ipc_connected = true;
                            }
                        }
                        if let Ok(Some(vol)) =
                            mpv_ipc_command(sock, json!(["get_property", "volume"]))
                        {
                            if let Some(v) = vol.as_f64() {
                                last_volume = v;
                            }
                        }
                        if let Ok(Some(m)) = mpv_ipc_command(sock, json!(["get_property", "mute"]))
                        {
                            if let Some(b) = m.as_bool() {
                                last_muted = b;
                            }
                        }

                        // Refresh track list periodically (on first ticks and every ~2s)
                        if tick % 4 == 0 {
                            if let Ok(Some(tl)) =
                                mpv_ipc_command(sock, json!(["get_property", "track-list"]))
                            {
                                let parsed = parse_tracks(&tl);
                                audio_tracks = parsed.0;
                                subtitle_tracks = parsed.1;
                                current_aid = parsed.2;
                                current_sid = parsed.3;
                            }
                        }

                        if last_duration > 0.0 && (last_time - last_saved_time).abs() >= 5.0 {
                            last_saved_time = last_time;
                            let (saved_time, total_time, _) =
                                compute_saved_position(last_time, last_duration);
                            persist_progress(app, req, saved_time, total_time);
                        }
                    }
                }

                let _ = app.emit(
                    "mpv:state",
                    PlayerStateEvent {
                        playing: true,
                        paused: last_paused,
                        time_pos: last_time,
                        duration: last_duration,
                        volume: last_volume,
                        muted: last_muted,
                        audio_tracks: audio_tracks.clone(),
                        subtitle_tracks: subtitle_tracks.clone(),
                        current_aid,
                        current_sid,
                        player_used: player_label.clone(),
                        ipc_connected,
                    },
                );

                tick = tick.wrapping_add(1);
                thread::sleep(Duration::from_millis(500));
            }
            Err(err) => {
                return Err(format!("Error monitoring media player process: {err}"));
            }
        }
    }

    if let Some(ref sock) = ipc_socket {
        let _ = fs::remove_file(sock);
    }
    if let Some(ref conf) = input_conf {
        let _ = fs::remove_file(conf);
    }

    let (final_watched, final_total, completed) = compute_saved_position(last_time, last_duration);
    if final_total > 0 {
        persist_progress(app, req, final_watched, final_total);
    }

    let _ = app.emit(
        "mpv:state",
        PlayerStateEvent {
            playing: false,
            paused: false,
            time_pos: final_watched as f64,
            duration: final_total as f64,
            volume: last_volume,
            muted: last_muted,
            audio_tracks,
            subtitle_tracks,
            current_aid,
            current_sid,
            player_used: player_label.clone(),
            ipc_connected: false,
        },
    );

    Ok(PlaybackResult {
        completed,
        time_watched: final_watched,
        total_time: final_total,
        player_used: player_label,
    })
}

#[tauri::command]
pub async fn play_local_media(
    app: AppHandle,
    db: tauri::State<'_, Database>,
    active: tauri::State<'_, ActivePlayer>,
    request: PlayLocalMediaRequest,
) -> Result<PlaybackResult, String> {
    let target = request.file_path.trim().to_string();
    let is_stream_url = target.starts_with("http://") || target.starts_with("https://");
    if !is_stream_url {
        let media_path = PathBuf::from(&target);
        if !media_path.is_file() {
            return Err(format!(
                "Media file does not exist on disk: {}",
                request.file_path
            ));
        }
    }

    let config = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        load_app_config(&conn)?
    };
    let torrserver_url = config.torrserver_url.clone();
    let cleanup_hash = request.stream_hash.clone();

    let detected = detect_player(&config.player_command).ok_or_else(|| {
        "No system video player found. Install mpv (recommended for Orange Pi: `sudo apt install -y mpv`) or vlc.".to_string()
    })?;

    let mut ipc_socket: Option<PathBuf> = None;
    #[cfg(unix)]
    if detected.kind == PlayerKind::Mpv {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        ipc_socket =
            Some(env::temp_dir().join(format!("pigeon-mpv-{}-{ts}.sock", std::process::id())));
    }

    // Signal any previously active external player to close
    let stop_flag = Arc::new(AtomicBool::new(false));
    {
        let mut guard = active.session.lock().map_err(|e| e.to_string())?;
        if let Some(prev) = guard.as_ref() {
            prev.stop_flag.store(true, Ordering::SeqCst);
        }
        *guard = Some(ActiveSession {
            stop_flag: stop_flag.clone(),
            ipc_socket: ipc_socket.clone(),
        });
    }

    let extra_args: Vec<String> = config
        .player_extra_args
        .split_whitespace()
        .map(ToOwned::to_owned)
        .collect();

    let app_handle = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut cmd = Command::new(&detected.binary);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        let start_sec = request.start_time.unwrap_or(0).max(0);
        let mut input_conf: Option<PathBuf> = None;

        match detected.kind {
            PlayerKind::Mpv => {
                cmd.arg("--fs")
                    .arg("--no-border")
                    .arg("--keep-open=no")
                    .arg("--save-position-on-quit=no")
                    .arg("--hwdec=auto-safe")
                    .arg("--osd-level=1")
                    .arg("--osd-duration=1800")
                    .arg("--osd-font-size=32")
                    .arg("--osd-color=#F3F2EF")
                    .arg("--osd-border-color=#0A0A0D")
                    .arg("--osd-border-size=2")
                    .arg("--osd-bar=yes")
                    .arg("--osd-bar-align-y=0.88")
                    .arg("--osd-bar-w=82")
                    .arg("--osd-bar-h=1.8")
                    .arg("--script-opts=osc-layout=bottombar,osc-seekbarstyle=bar,osc-seekbarhightlight=yes,osc-deadzonesize=0.8,osc-hidetimeout=2500,osc-fadeduration=150,osc-showwindowed=no,osc-windowcontrols=no,osc-boxalpha=70,osc-timems=no");

                if let Some(ref title) = request.title {
                    if !title.trim().is_empty() {
                        cmd.arg(format!("--force-media-title={title}"));
                    }
                }

                if start_sec > 5 {
                    cmd.arg(format!("--start={start_sec}"));
                }

                if let Some(ref sock) = ipc_socket {
                    cmd.arg(format!("--input-ipc-server={}", sock.display()));
                }

                #[cfg(unix)]
                {
                    if let Some(conf) = write_pigeon_mpv_input_conf() {
                        cmd.arg(format!("--input-conf={}", conf.display()));
                        input_conf = Some(conf);
                    }
                }

                if is_stream_url {
                    cmd.arg("--cache=yes")
                        .arg("--demuxer-max-bytes=64MiB")
                        .arg("--demuxer-max-back-bytes=16MiB")
                        .arg("--network-timeout=30")
                        .arg("--force-seekable=yes");
                }

                for arg in &extra_args {
                    cmd.arg(arg);
                }
                cmd.arg(&target);
            }
            PlayerKind::Vlc => {
                cmd.arg("--fullscreen").arg("--play-and-exit");
                if start_sec > 5 {
                    cmd.arg(format!("--start-time={start_sec}"));
                }
                for arg in &extra_args {
                    cmd.arg(arg);
                }
                cmd.arg(&target);
            }
            PlayerKind::Ffplay => {
                cmd.arg("-fs").arg("-autoexit");
                if start_sec > 5 {
                    cmd.arg("-ss").arg(start_sec.to_string());
                }
                for arg in &extra_args {
                    cmd.arg(arg);
                }
                cmd.arg(&target);
            }
            PlayerKind::Custom => {
                for arg in &extra_args {
                    cmd.arg(arg);
                }
                cmd.arg(&target);
            }
        }

        let child = cmd.spawn().map_err(|e| {
            format!(
                "Failed to launch {} ({}): {e}",
                detected.kind_label(),
                detected.binary
            )
        })?;

        wait_for_player(
            &app_handle,
            &request,
            child,
            ipc_socket,
            input_conf,
            stop_flag,
            detected.kind_label().to_string(),
        )
    })
    .await
    .map_err(|e| format!("Player task failed: {e}"))?;

    if let Ok(mut guard) = active.session.lock() {
        *guard = None;
    }

    if let Some(hash) = cleanup_hash.filter(|h| !h.trim().is_empty()) {
        crate::arr::remove_torrserver_hash(&torrserver_url, &hash).await;
    }

    result
}
