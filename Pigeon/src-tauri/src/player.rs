use crate::database::{load_app_config, save_watch_progress_conn, Database};
use serde::{Deserialize, Serialize};
use std::env;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};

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

#[derive(Default)]
pub struct ActivePlayer {
    stop_flag: Mutex<Option<Arc<AtomicBool>>>,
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
}

#[derive(Debug, Clone, Serialize)]
pub struct PlaybackResult {
    pub completed: bool,
    pub time_watched: i64,
    pub total_time: i64,
    pub player_used: String,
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

#[tauri::command]
pub fn stop_external_player(active: tauri::State<'_, ActivePlayer>) -> Result<(), String> {
    let guard = active.stop_flag.lock().map_err(|e| e.to_string())?;
    if let Some(flag) = guard.as_ref() {
        flag.store(true, Ordering::SeqCst);
    }
    Ok(())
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
fn mpv_ipc_query_f64(socket_path: &Path, property: &str) -> Option<f64> {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;

    let mut stream = UnixStream::connect(socket_path).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(400)));

    let payload = format!("{{\"command\":[\"get_property\",\"{property}\"],\"request_id\":1}}\n");
    stream.write_all(payload.as_bytes()).ok()?;

    let mut reader = BufReader::new(stream);
    for _ in 0..8 {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 {
            break;
        }
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&line) {
            if val.get("request_id").and_then(|v| v.as_i64()) == Some(1) {
                if val.get("error").and_then(|v| v.as_str()) == Some("success") {
                    return val.get("data").and_then(|v| v.as_f64());
                }
                return None;
            }
        }
    }
    None
}

#[cfg(unix)]
fn mpv_ipc_quit(socket_path: &Path) {
    use std::io::Write;
    use std::os::unix::net::UnixStream;

    if let Ok(mut stream) = UnixStream::connect(socket_path) {
        let _ = stream.set_write_timeout(Some(Duration::from_millis(300)));
        let _ = stream.write_all(b"{\"command\":[\"quit\"]}\n");
    }
}

fn wait_for_player(
    app: &AppHandle,
    req: &PlayLocalMediaRequest,
    mut child: Child,
    ipc_socket: Option<PathBuf>,
    stop_flag: Arc<AtomicBool>,
    player_label: String,
) -> Result<PlaybackResult, String> {
    let mut last_time: f64 = req.start_time.unwrap_or(0).max(0) as f64;
    let mut last_duration: f64 = 0.0;
    let mut last_saved_time: f64 = last_time;

    loop {
        if stop_flag.load(Ordering::SeqCst) {
            #[cfg(unix)]
            if let Some(ref sock) = ipc_socket {
                mpv_ipc_quit(sock);
                thread::sleep(Duration::from_millis(250));
            }
            let _ = child.kill();
            let _ = child.wait();
            break;
        }

        match child.try_wait() {
            Ok(Some(_status)) => break,
            Ok(None) => {
                #[cfg(unix)]
                if let Some(ref sock) = ipc_socket {
                    if sock.exists() {
                        if let Some(pos) = mpv_ipc_query_f64(sock, "time-pos") {
                            last_time = pos;
                        }
                        if let Some(dur) = mpv_ipc_query_f64(sock, "duration") {
                            if dur > 0.0 {
                                last_duration = dur;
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
                thread::sleep(Duration::from_millis(1000));
            }
            Err(err) => {
                return Err(format!("Error monitoring media player process: {err}"));
            }
        }
    }

    #[cfg(unix)]
    if let Some(ref sock) = ipc_socket {
        let _ = std::fs::remove_file(sock);
    }

    let (final_watched, final_total, completed) = compute_saved_position(last_time, last_duration);
    if final_total > 0 {
        persist_progress(app, req, final_watched, final_total);
    }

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
    let media_path = PathBuf::from(&request.file_path);
    if !media_path.is_file() {
        return Err(format!(
            "Media file does not exist on disk: {}",
            request.file_path
        ));
    }

    let config = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        load_app_config(&conn)?
    };

    let detected = detect_player(&config.player_command).ok_or_else(|| {
        "No system video player found. Install mpv (recommended for Orange Pi: `sudo apt install -y mpv`) or vlc.".to_string()
    })?;

    // Signal any previously active external player to close
    let stop_flag = Arc::new(AtomicBool::new(false));
    {
        let mut guard = active.stop_flag.lock().map_err(|e| e.to_string())?;
        if let Some(prev) = guard.as_ref() {
            prev.store(true, Ordering::SeqCst);
        }
        *guard = Some(stop_flag.clone());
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
        let mut ipc_socket: Option<PathBuf> = None;

        match detected.kind {
            PlayerKind::Mpv => {
                cmd.arg("--fs")
                    .arg("--keep-open=no")
                    .arg("--save-position-on-quit=no")
                    .arg("--hwdec=auto-safe");

                if let Some(ref title) = request.title {
                    if !title.trim().is_empty() {
                        cmd.arg(format!("--force-media-title={title}"));
                    }
                }

                if start_sec > 5 {
                    cmd.arg(format!("--start={start_sec}"));
                }

                #[cfg(unix)]
                {
                    let ts = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_millis())
                        .unwrap_or(0);
                    let sock = env::temp_dir()
                        .join(format!("pigeon-mpv-{}-{ts}.sock", std::process::id()));
                    cmd.arg(format!("--input-ipc-server={}", sock.display()));
                    ipc_socket = Some(sock);
                }

                for arg in &extra_args {
                    cmd.arg(arg);
                }
                cmd.arg(&media_path);
            }
            PlayerKind::Vlc => {
                cmd.arg("--fullscreen").arg("--play-and-exit");
                if start_sec > 5 {
                    cmd.arg(format!("--start-time={start_sec}"));
                }
                for arg in &extra_args {
                    cmd.arg(arg);
                }
                cmd.arg(&media_path);
            }
            PlayerKind::Ffplay => {
                cmd.arg("-fs").arg("-autoexit");
                if start_sec > 5 {
                    cmd.arg("-ss").arg(start_sec.to_string());
                }
                for arg in &extra_args {
                    cmd.arg(arg);
                }
                cmd.arg(&media_path);
            }
            PlayerKind::Custom => {
                for arg in &extra_args {
                    cmd.arg(arg);
                }
                cmd.arg(&media_path);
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
            stop_flag,
            detected.kind_label().to_string(),
        )
    })
    .await
    .map_err(|e| format!("Player task failed: {e}"))?;

    if let Ok(mut guard) = active.stop_flag.lock() {
        *guard = None;
    }

    result
}
