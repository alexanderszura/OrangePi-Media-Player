use crate::database::{load_app_config, AppConfig, Database};
use crate::player::detect_player;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

const VIDEO_EXTENSIONS: &[&str] = &[
    "mkv", "mp4", "m4v", "avi", "mov", "webm", "ts", "m2ts", "wmv", "flv",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaAvailability {
    /// "available" | "downloading" | "monitored" | "not_found"
    pub state: String,
    pub file_path: Option<String>,
    pub progress: Option<f64>,
    pub status_text: Option<String>,
    pub size_bytes: Option<u64>,
    pub arr_id: Option<i64>,
}

impl MediaAvailability {
    fn not_found() -> Self {
        Self {
            state: "not_found".to_string(),
            file_path: None,
            progress: None,
            status_text: None,
            size_bytes: None,
            arr_id: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EpisodeAvailability {
    pub season_number: i64,
    pub episode_number: i64,
    pub availability: MediaAvailability,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryItem {
    pub id: i64,
    pub media_type: String,
    pub title: String,
    pub release_date: Option<String>,
    pub poster_path: Option<String>,
    pub backdrop_path: Option<String>,
    pub overview: Option<String>,
    pub vote_average: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceHealth {
    pub configured: bool,
    pub reachable: bool,
    pub version: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StackStatus {
    pub media_dir_exists: bool,
    pub media_dir: String,
    pub radarr: ServiceHealth,
    pub sonarr: ServiceHealth,
    pub qbittorrent: ServiceHealth,
    pub torrserver: ServiceHealth,
    pub player_detected: Option<String>,
    pub player_message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamResolution {
    pub stream_url: String,
    pub is_local: bool,
    pub torrserver_hash: Option<String>,
    pub release_title: Option<String>,
    pub quality: Option<String>,
    pub seeders: Option<i64>,
    pub size_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StreamStatusEvent {
    pub stage: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadRequestResult {
    pub started: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredKeys {
    pub radarr_api_key: Option<String>,
    pub sonarr_api_key: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SystemStatusResponse {
    version: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RootFolder {
    path: String,
    accessible: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct QualityProfile {
    id: i64,
    name: String,
}

fn select_preferred_quality_profile_id(profiles: &[QualityProfile]) -> Option<i64> {
    if let Some(p) = profiles.iter().find(|p| {
        let lower = p.name.to_ascii_lowercase();
        lower.contains("720p") && lower.contains("1080p")
    }) {
        return Some(p.id);
    }
    if let Some(p) = profiles.iter().find(|p| {
        let lower = p.name.to_ascii_lowercase();
        lower.contains("1080p") && !lower.contains("2160") && !lower.contains("4k")
    }) {
        return Some(p.id);
    }
    if let Some(p) = profiles
        .iter()
        .find(|p| p.name.to_ascii_lowercase().contains("720p"))
    {
        return Some(p.id);
    }
    if let Some(p) = profiles.iter().find(|p| {
        let lower = p.name.to_ascii_lowercase();
        lower != "any" && lower != "sd"
    }) {
        return Some(p.id);
    }
    profiles.first().map(|p| p.id)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RadarrMovieFile {
    id: Option<i64>,
    path: Option<String>,
    relative_path: Option<String>,
    size: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ArrImage {
    cover_type: Option<String>,
    remote_url: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RadarrMovie {
    id: i64,
    tmdb_id: i64,
    title: String,
    year: Option<i64>,
    has_file: Option<bool>,
    monitored: Option<bool>,
    path: Option<String>,
    overview: Option<String>,
    movie_file: Option<RadarrMovieFile>,
    images: Option<Vec<ArrImage>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueuePage<T> {
    records: Vec<T>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueueStatusMessage {
    messages: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RadarrQueueRecord {
    id: i64,
    movie_id: Option<i64>,
    download_id: Option<String>,
    title: Option<String>,
    size: Option<f64>,
    sizeleft: Option<f64>,
    status: Option<String>,
    timeleft: Option<String>,
    status_messages: Option<Vec<QueueStatusMessage>>,
    movie: Option<RadarrMovie>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SonarrSeriesStats {
    episode_file_count: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SonarrSeries {
    id: i64,
    title: String,
    year: Option<i64>,
    tvdb_id: Option<i64>,
    tmdb_id: Option<i64>,
    path: Option<String>,
    overview: Option<String>,
    statistics: Option<SonarrSeriesStats>,
    images: Option<Vec<ArrImage>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SonarrEpisodeFile {
    id: Option<i64>,
    path: Option<String>,
    relative_path: Option<String>,
    size: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SonarrEpisode {
    id: i64,
    title: Option<String>,
    season_number: i64,
    episode_number: i64,
    has_file: Option<bool>,
    monitored: Option<bool>,
    episode_file: Option<SonarrEpisodeFile>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SonarrQueueRecord {
    id: i64,
    series_id: Option<i64>,
    episode_id: Option<i64>,
    download_id: Option<String>,
    title: Option<String>,
    size: Option<f64>,
    sizeleft: Option<f64>,
    status: Option<String>,
    timeleft: Option<String>,
    status_messages: Option<Vec<QueueStatusMessage>>,
    series: Option<SonarrSeries>,
    episode: Option<SonarrEpisode>,
}

#[derive(Debug, Clone, Deserialize)]
struct QbTorrent {
    hash: String,
    #[serde(default)]
    content_path: String,
    progress: f64,
    size: i64,
    amount_left: i64,
    dlspeed: i64,
    eta: i64,
    state: String,
}

fn format_eta_seconds(eta: i64) -> Option<String> {
    if eta <= 0 || eta >= 8_640_000 {
        return None;
    }
    let hours = eta / 3600;
    let mins = (eta % 3600) / 60;
    let secs = eta % 60;
    if hours > 0 {
        Some(format!("{hours:02}:{mins:02}:{secs:02}"))
    } else {
        Some(format!("{mins:02}:{secs:02}"))
    }
}

fn form_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

#[derive(Default)]
struct QbAuthCache {
    cookie: Option<String>,
    /// Keyed by (url, username, password) so changing settings invalidates cache immediately
    creds_key: Option<(String, String, String)>,
    /// Backoff timestamp after an auth failure so Pigeon never triggers qBittorrent's IP ban
    failed_until: Option<Instant>,
}

static QB_AUTH_CACHE: std::sync::OnceLock<Mutex<QbAuthCache>> = std::sync::OnceLock::new();

fn qb_cache() -> &'static Mutex<QbAuthCache> {
    QB_AUTH_CACHE.get_or_init(|| Mutex::new(QbAuthCache::default()))
}

static ARR_REFRESH_THROTTLE: std::sync::OnceLock<Mutex<HashMap<String, Instant>>> =
    std::sync::OnceLock::new();

async fn nudge_arr_import_if_ready(client: &Client, service: &str, base: &str, api_key: &str) {
    let should_nudge = {
        let map = ARR_REFRESH_THROTTLE.get_or_init(|| Mutex::new(HashMap::new()));
        if let Ok(mut guard) = map.lock() {
            let now = Instant::now();
            match guard.get(service) {
                Some(last) if now.duration_since(*last) < Duration::from_secs(15) => false,
                _ => {
                    guard.insert(service.to_string(), now);
                    true
                }
            }
        } else {
            false
        }
    };

    if !should_nudge {
        return;
    }

    let _ = client
        .post(format!("{base}/api/v3/command"))
        .header("X-Api-Key", api_key)
        .json(&json!({ "name": "RefreshMonitoredDownloads" }))
        .send()
        .await;
}

enum QbAuthHeader {
    None,
    Bearer(String),
    Cookie(String),
}

fn apply_qb_auth(req: reqwest::RequestBuilder, auth: &QbAuthHeader) -> reqwest::RequestBuilder {
    match auth {
        QbAuthHeader::None => req,
        QbAuthHeader::Bearer(token) => req.header("Authorization", format!("Bearer {token}")),
        QbAuthHeader::Cookie(sid) => req.header("Cookie", sid),
    }
}

async fn qbittorrent_auth_header(
    client: &Client,
    config: &AppConfig,
    force_refresh: bool,
) -> Result<QbAuthHeader, String> {
    let base = config.qbittorrent_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err("qBittorrent URL is not set".to_string());
    }

    let secret = config.qbittorrent_password.trim();
    if secret.is_empty() {
        return Ok(QbAuthHeader::None);
    }

    // qBittorrent 5.3+ API keys start with `qbt_` and authenticate via Bearer token
    if secret.starts_with("qbt_") {
        return Ok(QbAuthHeader::Bearer(secret.to_string()));
    }

    let creds_key = (
        base.to_string(),
        config.qbittorrent_username.trim().to_string(),
        config.qbittorrent_password.clone(),
    );

    if !force_refresh {
        if let Ok(cache) = qb_cache().lock() {
            if cache.creds_key.as_ref() == Some(&creds_key) {
                if let Some(ref sid) = cache.cookie {
                    return Ok(QbAuthHeader::Cookie(sid.clone()));
                }
                if let Some(until) = cache.failed_until {
                    if Instant::now() < until {
                        return Err(
                            "qBittorrent login failed recently (retrying shortly; check credentials in Settings)"
                                .to_string(),
                        );
                    }
                }
            }
        }
    }

    let body = format!(
        "username={}&password={}",
        form_encode_component(config.qbittorrent_username.trim()),
        form_encode_component(&config.qbittorrent_password),
    );

    let resp = client
        .post(format!("{base}/api/v2/auth/login"))
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("Origin", base)
        .header("Referer", base)
        .body(body)
        .send()
        .await
        .map_err(|e| format!("Unreachable: {e}"))?;

    let status = resp.status();
    let sid = resp
        .headers()
        .get_all(reqwest::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .filter_map(|s| s.split(';').next())
        .find(|pair| pair.trim_start().starts_with("SID="))
        .map(|s| s.trim().to_string());

    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() || text.trim().eq_ignore_ascii_case("Fails.") {
        if let Ok(mut cache) = qb_cache().lock() {
            cache.creds_key = Some(creds_key);
            cache.cookie = None;
            cache.failed_until = Some(Instant::now() + Duration::from_secs(60));
        }
        let detail = if text.trim().is_empty() {
            format!("HTTP {status}")
        } else {
            text.trim().to_string()
        };
        return Err(format!("qBittorrent auth failed: {detail}"));
    }

    if let Ok(mut cache) = qb_cache().lock() {
        cache.creds_key = Some(creds_key);
        cache.cookie = sid.clone();
        cache.failed_until = None;
    }

    Ok(match sid {
        Some(c) => QbAuthHeader::Cookie(c),
        None => QbAuthHeader::None,
    })
}

async fn fetch_qbittorrent_map(client: &Client, config: &AppConfig) -> HashMap<String, QbTorrent> {
    let base = config.qbittorrent_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return HashMap::new();
    }

    let auth = match qbittorrent_auth_header(client, config, false).await {
        Ok(a) => a,
        Err(_) => return HashMap::new(),
    };

    let Ok(mut resp) = apply_qb_auth(client.get(format!("{base}/api/v2/torrents/info")), &auth)
        .send()
        .await
    else {
        return HashMap::new();
    };

    // If cached cookie expired (403) and using password auth, re-login once
    if resp.status().as_u16() == 403
        && matches!(auth, QbAuthHeader::Cookie(_))
        && !config.qbittorrent_password.is_empty()
    {
        if let Ok(fresh_auth) = qbittorrent_auth_header(client, config, true).await {
            if let Ok(retry_resp) =
                apply_qb_auth(client.get(format!("{base}/api/v2/torrents/info")), &fresh_auth)
                    .send()
                    .await
            {
                resp = retry_resp;
            }
        }
    }

    if !resp.status().is_success() {
        return HashMap::new();
    }

    let Ok(torrents) = resp.json::<Vec<QbTorrent>>().await else {
        return HashMap::new();
    };

    torrents
        .into_iter()
        .map(|t| (t.hash.to_ascii_lowercase(), t))
        .collect()
}

async fn check_qbittorrent_service(client: &Client, config: &AppConfig) -> ServiceHealth {
    let base = config.qbittorrent_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return ServiceHealth {
            configured: false,
            reachable: false,
            version: None,
            message: "qBittorrent URL is not set (optional, enables real-time %)".to_string(),
        };
    }

    let auth = match qbittorrent_auth_header(client, config, true).await {
        Ok(a) => a,
        Err(msg) => {
            return ServiceHealth {
                configured: !config.qbittorrent_password.is_empty(),
                reachable: false,
                version: None,
                message: msg,
            };
        }
    };

    match apply_qb_auth(client.get(format!("{base}/api/v2/app/version")), &auth)
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => {
            let ver = resp.text().await.ok().map(|s| s.trim().to_string());
            ServiceHealth {
                configured: true,
                reachable: true,
                version: ver.clone(),
                message: format!(
                    "Connected{} (live % active)",
                    ver.map(|v| format!(" ({v})")).unwrap_or_default()
                ),
            }
        }
        Ok(resp) if resp.status().as_u16() == 403 => ServiceHealth {
            configured: false,
            reachable: false,
            version: None,
            message: "Enter your qBittorrent API key (qbt_...) or WebUI password for live progress"
                .to_string(),
        },
        Ok(resp) => ServiceHealth {
            configured: true,
            reachable: false,
            version: None,
            message: format!("HTTP {} from qBittorrent", resp.status()),
        },
        Err(err) => ServiceHealth {
            configured: true,
            reachable: false,
            version: None,
            message: format!("Unreachable: {err}"),
        },
    }
}

fn format_queue_status(
    status: Option<&str>,
    status_messages: Option<&[QueueStatusMessage]>,
) -> String {
    let base = status.unwrap_or("downloading");
    let detail = status_messages
        .and_then(|list| {
            list.iter()
                .filter_map(|m| m.messages.as_ref())
                .flatten()
                .find(|msg| !msg.trim().is_empty())
        });
    match detail {
        Some(msg) => format!("{base} — {msg}"),
        None => base.to_string(),
    }
}

fn build_client() -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|e| format!("Failed to initialize HTTP client: {e}"))
}

fn build_status_client() -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(4))
        .build()
        .map_err(|e| format!("Failed to initialize status HTTP client: {e}"))
}

fn build_stream_client() -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(45))
        .build()
        .map_err(|e| format!("Failed to initialize streaming HTTP client: {e}"))
}

async fn check_torrserver_service(client: &Client, config: &AppConfig) -> ServiceHealth {
    let base = config.torrserver_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return ServiceHealth {
            configured: false,
            reachable: false,
            version: None,
            message: "TorrServer URL is not set (required for direct streaming)".to_string(),
        };
    }

    match client.get(format!("{base}/echo")).send().await {
        Ok(resp) if resp.status().is_success() => {
            let ver = resp
                .text()
                .await
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            ServiceHealth {
                configured: true,
                reachable: true,
                version: ver.clone(),
                message: format!(
                    "Connected{} (RAM streaming ready)",
                    ver.map(|v| format!(" ({v})")).unwrap_or_default()
                ),
            }
        }
        Ok(resp) => ServiceHealth {
            configured: true,
            reachable: false,
            version: None,
            message: format!("HTTP {} from TorrServer", resp.status()),
        },
        Err(err) => ServiceHealth {
            configured: true,
            reachable: false,
            version: None,
            message: format!("Unreachable: {err}"),
        },
    }
}

pub async fn remove_torrserver_hash(torrserver_url: &str, hash: &str) {
    let base = torrserver_url.trim().trim_end_matches('/');
    if base.is_empty() || hash.trim().is_empty() {
        return;
    }
    let Ok(client) = build_client() else {
        return;
    };
    let _ = client
        .post(format!("{base}/torrents"))
        .json(&json!({
            "action": "rem",
            "hash": hash
        }))
        .send()
        .await;
}

fn get_config(db: &tauri::State<'_, Database>) -> Result<AppConfig, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;
    load_app_config(&conn)
}

fn has_arr_credentials(url: &str, api_key: &str) -> bool {
    !url.trim().is_empty() && !api_key.trim().is_empty()
}

fn is_video_file(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|e| e.to_str())
            .map(|ext| VIDEO_EXTENSIONS.iter().any(|v| v.eq_ignore_ascii_case(ext)))
            .unwrap_or(false)
}

fn normalize_text(input: &str) -> String {
    input
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn resolve_container_path(
    media_dir: &str,
    raw_file_path: Option<&str>,
    item_folder: Option<&str>,
    relative_path: Option<&str>,
) -> Option<String> {
    let mut candidates: Vec<PathBuf> = Vec::new();

    if let Some(raw) = raw_file_path.filter(|s| !s.trim().is_empty()) {
        candidates.push(PathBuf::from(raw));
        for prefix in ["/data/media/", "/media/", "/data/"] {
            if let Some(rest) = raw.strip_prefix(prefix) {
                candidates.push(Path::new(media_dir).join(rest));
            }
        }
        if let Some(rest) = raw.strip_prefix("/movies/") {
            candidates.push(Path::new(media_dir).join("movies").join(rest));
        }
        if let Some(rest) = raw.strip_prefix("/tv/") {
            candidates.push(Path::new(media_dir).join("tv").join(rest));
        }
    }

    if let (Some(folder), Some(rel)) = (item_folder, relative_path) {
        let joined = Path::new(folder).join(rel);
        let joined_str = joined.to_string_lossy().to_string();
        candidates.push(joined);
        for prefix in ["/data/media/", "/media/", "/data/"] {
            if let Some(rest) = joined_str.strip_prefix(prefix) {
                candidates.push(Path::new(media_dir).join(rest));
            }
        }
    }

    for candidate in candidates {
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().to_string());
        }
    }

    None
}

fn collect_video_files(dir: &Path, max_depth: usize, out: &mut Vec<PathBuf>) {
    if max_depth == 0 || !dir.is_dir() {
        return;
    }

    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_video_files(&path, max_depth - 1, out);
        } else if is_video_file(&path) {
            out.push(path);
        }
    }
}

fn find_local_movie_file(
    media_dir: &str,
    tmdb_id: i64,
    title: Option<&str>,
    release_date: Option<&str>,
) -> Option<String> {
    let base = Path::new(media_dir);
    let movies_dir = base.join("movies");
    let mut files = Vec::new();
    collect_video_files(&movies_dir, 3, &mut files);
    if files.is_empty() {
        collect_video_files(base, 2, &mut files);
    }

    let tmdb_marker = format!("tmdb-{tmdb_id}");
    for file in &files {
        let path_lower = file.to_string_lossy().to_ascii_lowercase();
        if path_lower.contains(&tmdb_marker) {
            return Some(file.to_string_lossy().to_string());
        }
    }

    let title_str = title?;
    let normalized_title = normalize_text(title_str);
    let tokens: Vec<&str> = normalized_title
        .split_whitespace()
        .filter(|t| t.len() >= 2)
        .collect();
    if tokens.is_empty() {
        return None;
    }

    let year = release_date
        .and_then(|d| d.split('-').next())
        .filter(|y| y.len() == 4);

    let mut best: Option<(usize, u64, PathBuf)> = None;
    for file in files {
        let rel = file.strip_prefix(base).unwrap_or(&file);
        let haystack = normalize_text(&rel.to_string_lossy());
        let matched_all = tokens.iter().all(|tok| haystack.contains(tok));
        if !matched_all {
            continue;
        }

        let mut score = tokens.len() * 10;
        if let Some(y) = year {
            if haystack.contains(y) {
                score += 20;
            }
        }
        let size = fs::metadata(&file).map(|m| m.len()).unwrap_or(0);

        match &best {
            Some((best_score, best_size, _))
                if *best_score > score || (*best_score == score && *best_size >= size) => {}
            _ => best = Some((score, size, file)),
        }
    }

    best.map(|(_, _, path)| path.to_string_lossy().to_string())
}

fn matches_episode_code(haystack_lower: &str, season: i64, episode: i64) -> bool {
    let patterns = [
        format!("s{:02}e{:02}", season, episode),
        format!("s{}e{:02}", season, episode),
        format!("s{:02}e{}", season, episode),
        format!("{}x{:02}", season, episode),
    ];

    patterns.iter().any(|p| {
        if let Some(idx) = haystack_lower.find(p) {
            let after = idx + p.len();
            let next_is_digit = haystack_lower
                .as_bytes()
                .get(after)
                .map(|b| b.is_ascii_digit())
                .unwrap_or(false);
            !next_is_digit
        } else {
            false
        }
    })
}

fn match_local_episode_in_files(
    base: &Path,
    files: &[PathBuf],
    tmdb_id: i64,
    season: i64,
    episode: i64,
    title: Option<&str>,
) -> Option<String> {
    let tmdb_marker = format!("tmdb-{tmdb_id}");
    let normalized_title = title.map(normalize_text).unwrap_or_default();
    let tokens: Vec<&str> = normalized_title
        .split_whitespace()
        .filter(|t| t.len() >= 2)
        .collect();

    let mut best: Option<(u64, &PathBuf)> = None;
    for file in files {
        let rel = file.strip_prefix(base).unwrap_or(file);
        let rel_lower = rel.to_string_lossy().to_ascii_lowercase();
        if !matches_episode_code(&rel_lower, season, episode) {
            continue;
        }

        let norm_rel = normalize_text(&rel_lower);
        let title_matches = rel_lower.contains(&tmdb_marker)
            || (!tokens.is_empty() && tokens.iter().all(|tok| norm_rel.contains(tok)));
        if !title_matches {
            continue;
        }

        let size = fs::metadata(file).map(|m| m.len()).unwrap_or(0);
        match &best {
            Some((best_size, _)) if *best_size >= size => {}
            _ => best = Some((size, file)),
        }
    }

    best.map(|(_, path)| path.to_string_lossy().to_string())
}

fn find_local_episode_file(
    media_dir: &str,
    tmdb_id: i64,
    season: i64,
    episode: i64,
    title: Option<&str>,
) -> Option<String> {
    let base = Path::new(media_dir);
    let tv_dir = base.join("tv");
    let mut files = Vec::new();
    collect_video_files(&tv_dir, 4, &mut files);
    match_local_episode_in_files(base, &files, tmdb_id, season, episode, title)
}

fn compute_queue_progress(size: Option<f64>, sizeleft: Option<f64>) -> Option<f64> {
    let total = size?;
    let left = sizeleft?;
    if total <= 0.0 {
        return None;
    }
    let pct = ((total - left) / total * 100.0).clamp(0.0, 100.0);
    Some((pct * 10.0).round() / 10.0)
}

async fn check_arr_service(client: &Client, name: &str, url: &str, api_key: &str) -> ServiceHealth {
    if !has_arr_credentials(url, api_key) {
        return ServiceHealth {
            configured: false,
            reachable: false,
            version: None,
            message: format!("{name} URL or API key is not set"),
        };
    }

    let base = url.trim_end_matches('/');
    let endpoint = format!("{base}/api/v3/system/status");
    match client.get(&endpoint).header("X-Api-Key", api_key).send().await {
        Ok(resp) if resp.status().is_success() => {
            let version = resp
                .json::<SystemStatusResponse>()
                .await
                .ok()
                .and_then(|s| s.version);

            let mut warnings: Vec<&str> = Vec::new();
            if let Ok(r) = client
                .get(format!("{base}/api/v3/indexer"))
                .header("X-Api-Key", api_key)
                .send()
                .await
            {
                if let Ok(items) = r.json::<Vec<Value>>().await {
                    if items.is_empty() {
                        warnings.push("no indexers");
                    }
                }
            }
            if let Ok(r) = client
                .get(format!("{base}/api/v3/downloadclient"))
                .header("X-Api-Key", api_key)
                .send()
                .await
            {
                if let Ok(items) = r.json::<Vec<Value>>().await {
                    if items.is_empty() {
                        warnings.push("no download client");
                    }
                }
            }
            if let Ok(r) = client
                .get(format!("{base}/api/v3/rootfolder"))
                .header("X-Api-Key", api_key)
                .send()
                .await
            {
                if let Ok(folders) = r.json::<Vec<RootFolder>>().await {
                    let has_accessible = folders
                        .iter()
                        .any(|f| f.accessible.unwrap_or(true));
                    if !has_accessible {
                        warnings.push("no accessible root folder");
                    }
                }
            }

            let ver_str = version
                .as_ref()
                .map(|v| format!(" (v{v})"))
                .unwrap_or_default();
            let message = if warnings.is_empty() {
                format!("Connected{ver_str}")
            } else {
                format!("Connected{ver_str} — missing: {}", warnings.join(", "))
            };

            ServiceHealth {
                configured: true,
                reachable: warnings.is_empty(),
                version,
                message,
            }
        }
        Ok(resp) => ServiceHealth {
            configured: true,
            reachable: false,
            version: None,
            message: format!("HTTP {} from {name}", resp.status()),
        },
        Err(err) => ServiceHealth {
            configured: true,
            reachable: false,
            version: None,
            message: format!("Unreachable: {err}"),
        },
    }
}

async fn validate_arr_download_ready(
    client: &Client,
    name: &str,
    base: &str,
    api_key: &str,
) -> Result<(), String> {
    let mut issues: Vec<String> = Vec::new();

    if let Ok(resp) = client
        .get(format!("{base}/api/v3/indexer"))
        .header("X-Api-Key", api_key)
        .send()
        .await
    {
        if let Ok(indexers) = resp.json::<Vec<Value>>().await {
            if indexers.is_empty() {
                issues.push(format!(
                    "no indexers in {name} (add indexers in Prowlarr and connect {name} under Settings -> Apps)"
                ));
            }
        }
    }

    if let Ok(resp) = client
        .get(format!("{base}/api/v3/downloadclient"))
        .header("X-Api-Key", api_key)
        .send()
        .await
    {
        if let Ok(clients) = resp.json::<Vec<Value>>().await {
            if clients.is_empty() {
                issues.push(format!(
                    "no download client in {name} (add qBittorrent in {name} -> Settings -> Download Clients)"
                ));
            }
        }
    }

    if !issues.is_empty() {
        return Err(format!("Cannot download yet: {}.", issues.join("; ")));
    }

    Ok(())
}

fn extract_xml_api_key(path: &Path) -> Option<String> {
    let content = fs::read_to_string(path).ok()?;
    let start = content.find("<ApiKey>")? + "<ApiKey>".len();
    let end = content[start..].find("</ApiKey>")? + start;
    let key = content[start..end].trim();
    if key.is_empty() {
        None
    } else {
        Some(key.to_string())
    }
}

#[tauri::command]
pub async fn discover_local_arr_keys(db: tauri::State<'_, Database>) -> Result<DiscoveredKeys, String> {
    let config = get_config(&db)?;
    let media_path = PathBuf::from(&config.media_dir);

    // Search sibling Docker stack layout:
    //   <stack>/downloads/media  -> <stack>/config/{radarr,sonarr}/config.xml
    //   <stack>/media            -> <stack>/config/{radarr,sonarr}/config.xml
    let mut stack_roots: Vec<PathBuf> = Vec::new();
    if let Some(p1) = media_path.parent() {
        stack_roots.push(p1.to_path_buf());
        if let Some(p2) = p1.parent() {
            stack_roots.push(p2.to_path_buf());
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        stack_roots.push(PathBuf::from(home).join("Documents/projects/seerr"));
    }

    let mut radarr_api_key = None;
    let mut sonarr_api_key = None;

    for root in stack_roots {
        if radarr_api_key.is_none() {
            radarr_api_key = extract_xml_api_key(&root.join("config/radarr/config.xml"));
        }
        if sonarr_api_key.is_none() {
            sonarr_api_key = extract_xml_api_key(&root.join("config/sonarr/config.xml"));
        }
    }

    Ok(DiscoveredKeys {
        radarr_api_key,
        sonarr_api_key,
    })
}

#[tauri::command]
pub async fn test_media_stack(db: tauri::State<'_, Database>) -> Result<StackStatus, String> {
    let config = get_config(&db)?;
    let client = build_client()?;

    let media_dir_exists = !config.media_dir.trim().is_empty() && Path::new(&config.media_dir).is_dir();
    let radarr = check_arr_service(&client, "Radarr", &config.radarr_url, &config.radarr_api_key).await;
    let sonarr = check_arr_service(&client, "Sonarr", &config.sonarr_url, &config.sonarr_api_key).await;
    let qbittorrent = check_qbittorrent_service(&client, &config).await;
    let torrserver = check_torrserver_service(&client, &config).await;

    let detected = detect_player(&config.player_command);
    let (player_detected, player_message) = match detected {
        Some(player) => (
            Some(player.binary.clone()),
            format!("Using {} ({})", player.kind_label(), player.binary),
        ),
        None => (
            None,
            "No native player found (install mpv or vlc, e.g. `sudo apt install mpv`)".to_string(),
        ),
    };

    Ok(StackStatus {
        media_dir_exists,
        media_dir: config.media_dir,
        radarr,
        sonarr,
        qbittorrent,
        torrserver,
        player_detected,
        player_message,
    })
}

#[tauri::command]
pub async fn get_movie_media_status(
    db: tauri::State<'_, Database>,
    tmdb_id: i64,
    title: Option<String>,
    release_date: Option<String>,
) -> Result<MediaAvailability, String> {
    let config = get_config(&db)?;

    if has_arr_credentials(&config.radarr_url, &config.radarr_api_key) {
        let client = build_status_client()?;
        let base = config.radarr_url.trim_end_matches('/');

        let movie_resp = client
            .get(format!("{base}/api/v3/movie?tmdbId={tmdb_id}"))
            .header("X-Api-Key", &config.radarr_api_key)
            .send()
            .await;

        if let Ok(resp) = movie_resp {
            if resp.status().is_success() {
                if let Ok(movies) = resp.json::<Vec<RadarrMovie>>().await {
                    if let Some(movie) = movies.into_iter().next() {
                        if movie.has_file.unwrap_or(false) {
                            let file_path = resolve_container_path(
                                &config.media_dir,
                                movie.movie_file.as_ref().and_then(|f| f.path.as_deref()),
                                movie.path.as_deref(),
                                movie
                                    .movie_file
                                    .as_ref()
                                    .and_then(|f| f.relative_path.as_deref()),
                            )
                            .or_else(|| {
                                find_local_movie_file(
                                    &config.media_dir,
                                    tmdb_id,
                                    Some(&movie.title),
                                    release_date.as_deref(),
                                )
                            });

                            if let Some(path) = file_path {
                                return Ok(MediaAvailability {
                                    state: "available".to_string(),
                                    file_path: Some(path),
                                    progress: Some(100.0),
                                    status_text: Some("Ready to play".to_string()),
                                    size_bytes: movie.movie_file.and_then(|f| f.size),
                                    arr_id: Some(movie.id),
                                });
                            }
                        }

                        // Check active Radarr download queue
                        if let Ok(q_resp) = client
                            .get(format!("{base}/api/v3/queue?pageSize=200"))
                            .header("X-Api-Key", &config.radarr_api_key)
                            .send()
                            .await
                        {
                            if let Ok(queue) = q_resp.json::<QueuePage<RadarrQueueRecord>>().await {
                                if let Some(item) =
                                    queue.records.into_iter().find(|r| r.movie_id == Some(movie.id))
                                {
                                    let qb_map = fetch_qbittorrent_map(&client, &config).await;
                                    let live = item
                                        .download_id
                                        .as_deref()
                                        .and_then(|h| qb_map.get(&h.to_ascii_lowercase()));

                                    if let Some(t) = live {
                                        if t.progress >= 0.999 && t.amount_left == 0 {
                                            nudge_arr_import_if_ready(
                                                &client,
                                                "radarr",
                                                base,
                                                &config.radarr_api_key,
                                            )
                                            .await;
                                        }
                                    }
                                    let pct = live
                                        .map(|t| (t.progress.clamp(0.0, 1.0) * 1000.0).round() / 10.0)
                                        .or_else(|| compute_queue_progress(item.size, item.sizeleft));
                                    let time_left = live
                                        .and_then(|t| format_eta_seconds(t.eta))
                                        .or_else(|| item.timeleft.filter(|t| !t.trim().is_empty()));
                                    let status_base = live
                                        .map(|t| t.state.as_str())
                                        .or(item.status.as_deref());
                                    let status_fmt = format_queue_status(
                                        status_base,
                                        item.status_messages.as_deref(),
                                    );
                                    let status_text = match time_left {
                                        Some(t) => format!("{status_fmt} ({t} left)"),
                                        None => status_fmt,
                                    };
                                    return Ok(MediaAvailability {
                                        state: "downloading".to_string(),
                                        file_path: None,
                                        progress: pct,
                                        status_text: Some(status_text),
                                        size_bytes: live
                                            .map(|t| t.size.max(0) as u64)
                                            .or_else(|| item.size.map(|s| s as u64)),
                                        arr_id: Some(movie.id),
                                    });
                                }
                            }
                        }

                        if movie.monitored.unwrap_or(false) {
                            return Ok(MediaAvailability {
                                state: "monitored".to_string(),
                                file_path: None,
                                progress: None,
                                status_text: Some("Looking for a 720p/1080p release...".to_string()),
                                size_bytes: None,
                                arr_id: Some(movie.id),
                            });
                        }
                    }
                }
            }
        }
    }

    if let Some(local_path) = find_local_movie_file(
        &config.media_dir,
        tmdb_id,
        title.as_deref(),
        release_date.as_deref(),
    ) {
        let size_bytes = fs::metadata(&local_path).ok().map(|m| m.len());
        return Ok(MediaAvailability {
            state: "available".to_string(),
            file_path: Some(local_path),
            progress: Some(100.0),
            status_text: Some("Found in local media folder".to_string()),
            size_bytes,
            arr_id: None,
        });
    }

    Ok(MediaAvailability::not_found())
}

async fn find_sonarr_series_by_tmdb(
    client: &Client,
    base: &str,
    api_key: &str,
    tmdb_id: i64,
) -> Option<SonarrSeries> {
    let all_series: Vec<SonarrSeries> = client
        .get(format!("{base}/api/v3/series"))
        .header("X-Api-Key", api_key)
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;

    if all_series.is_empty() {
        return None;
    }

    if let Some(found) = all_series.iter().find(|s| s.tmdb_id == Some(tmdb_id)) {
        return Some(SonarrSeries {
            id: found.id,
            title: found.title.clone(),
            year: found.year,
            tvdb_id: found.tvdb_id,
            tmdb_id: found.tmdb_id,
            path: found.path.clone(),
            overview: found.overview.clone(),
            statistics: None,
            images: None,
        });
    }

    // Only hit remote SkyHook lookup if any local Sonarr series lacks a tmdbId
    if !all_series.iter().any(|s| s.tmdb_id.is_none()) {
        return None;
    }

    // Fallback: lookup tvdbId via Sonarr lookup endpoint
    let lookup: Vec<Value> = client
        .get(format!("{base}/api/v3/series/lookup?term=tmdb:{tmdb_id}"))
        .header("X-Api-Key", api_key)
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;

    let lookup_tvdb_id = lookup
        .first()
        .and_then(|v| v.get("tvdbId"))
        .and_then(|v| v.as_i64())?;

    all_series
        .into_iter()
        .find(|s| s.tvdb_id == Some(lookup_tvdb_id))
}

#[tauri::command]
pub async fn get_tv_season_status(
    db: tauri::State<'_, Database>,
    tmdb_id: i64,
    season_number: i64,
    title: Option<String>,
) -> Result<Vec<EpisodeAvailability>, String> {
    let config = get_config(&db)?;
    let mut results: HashMap<i64, EpisodeAvailability> = HashMap::new();

    let base_media = Path::new(&config.media_dir);
    let tv_dir = base_media.join("tv");
    let mut local_files = Vec::new();
    collect_video_files(&tv_dir, 4, &mut local_files);

    if has_arr_credentials(&config.sonarr_url, &config.sonarr_api_key) {
        let client = build_status_client()?;
        let base = config.sonarr_url.trim_end_matches('/');

        if let Some(series) =
            find_sonarr_series_by_tmdb(&client, base, &config.sonarr_api_key, tmdb_id).await
        {
            let episodes_resp = client
                .get(format!(
                    "{base}/api/v3/episode?seriesId={}&seasonNumber={season_number}&includeEpisodeFile=true",
                    series.id
                ))
                .header("X-Api-Key", &config.sonarr_api_key)
                .send()
                .await;

            let queue_map: HashMap<i64, SonarrQueueRecord> = match client
                .get(format!("{base}/api/v3/queue?pageSize=200&includeEpisode=true"))
                .header("X-Api-Key", &config.sonarr_api_key)
                .send()
                .await
            {
                Ok(resp) => resp
                    .json::<QueuePage<SonarrQueueRecord>>()
                    .await
                    .map(|q| {
                        q.records
                            .into_iter()
                            .filter(|r| r.series_id == Some(series.id))
                            .filter_map(|r| r.episode_id.map(|eid| (eid, r)))
                            .collect()
                    })
                    .unwrap_or_default(),
                Err(_) => HashMap::new(),
            };

            let qb_map = if !queue_map.is_empty() {
                fetch_qbittorrent_map(&client, &config).await
            } else {
                HashMap::new()
            };

            if let Ok(resp) = episodes_resp {
                if let Ok(episodes) = resp.json::<Vec<SonarrEpisode>>().await {
                    for ep in episodes {
                        let availability = if ep.has_file.unwrap_or(false) {
                            let resolved = resolve_container_path(
                                &config.media_dir,
                                ep.episode_file.as_ref().and_then(|f| f.path.as_deref()),
                                series.path.as_deref(),
                                ep.episode_file
                                    .as_ref()
                                    .and_then(|f| f.relative_path.as_deref()),
                            )
                            .or_else(|| {
                                match_local_episode_in_files(
                                    base_media,
                                    &local_files,
                                    tmdb_id,
                                    ep.season_number,
                                    ep.episode_number,
                                    Some(&series.title),
                                )
                            });

                            if let Some(path) = resolved {
                                MediaAvailability {
                                    state: "available".to_string(),
                                    file_path: Some(path),
                                    progress: Some(100.0),
                                    status_text: Some("Ready to play".to_string()),
                                    size_bytes: ep.episode_file.and_then(|f| f.size),
                                    arr_id: Some(ep.id),
                                }
                            } else {
                                MediaAvailability::not_found()
                            }
                        } else if let Some(q) = queue_map.get(&ep.id) {
                            let live = q
                                .download_id
                                .as_deref()
                                .and_then(|h| qb_map.get(&h.to_ascii_lowercase()));
                            let pct = live
                                .map(|t| (t.progress.clamp(0.0, 1.0) * 1000.0).round() / 10.0)
                                .or_else(|| compute_queue_progress(q.size, q.sizeleft));
                            let time_left = live
                                .and_then(|t| format_eta_seconds(t.eta))
                                .or_else(|| q.timeleft.clone().filter(|t| !t.trim().is_empty()));
                            let status_base = live
                                .map(|t| t.state.as_str())
                                .or(q.status.as_deref());
                            let status_fmt = format_queue_status(
                                status_base,
                                q.status_messages.as_deref(),
                            );
                            let status_text = match time_left {
                                Some(t) => format!("{status_fmt} ({t} left)"),
                                None => status_fmt,
                            };
                            MediaAvailability {
                                state: "downloading".to_string(),
                                file_path: None,
                                progress: pct,
                                status_text: Some(status_text),
                                size_bytes: q.size.map(|s| s as u64),
                                arr_id: Some(ep.id),
                            }
                        } else if ep.monitored.unwrap_or(false) {
                            MediaAvailability {
                                state: "monitored".to_string(),
                                file_path: None,
                                progress: None,
                                status_text: Some("Searching / waiting for release".to_string()),
                                size_bytes: None,
                                arr_id: Some(ep.id),
                            }
                        } else {
                            MediaAvailability::not_found()
                        };

                        results.insert(
                            ep.episode_number,
                            EpisodeAvailability {
                                season_number: ep.season_number,
                                episode_number: ep.episode_number,
                                availability,
                            },
                        );
                    }
                }
            }
        }
    }

    // Supplement with local folder scan (using the pre-scanned local_files list)
    if !local_files.is_empty() {
        for ep_num in 1..=100 {
            if results
                .get(&ep_num)
                .map(|r| r.availability.state == "available")
                .unwrap_or(false)
            {
                continue;
            }
            if let Some(path) = match_local_episode_in_files(
                base_media,
                &local_files,
                tmdb_id,
                season_number,
                ep_num,
                title.as_deref(),
            ) {
                let size_bytes = fs::metadata(&path).ok().map(|m| m.len());
                results.insert(
                    ep_num,
                    EpisodeAvailability {
                        season_number,
                        episode_number: ep_num,
                        availability: MediaAvailability {
                            state: "available".to_string(),
                            file_path: Some(path),
                            progress: Some(100.0),
                            status_text: Some("Found in local media folder".to_string()),
                            size_bytes,
                            arr_id: None,
                        },
                    },
                );
            }
        }
    }

    let mut list: Vec<EpisodeAvailability> = results.into_values().collect();
    list.sort_by_key(|e| e.episode_number);
    Ok(list)
}

#[tauri::command]
pub async fn get_episode_media_status(
    db: tauri::State<'_, Database>,
    tmdb_id: i64,
    season_number: i64,
    episode_number: i64,
    title: Option<String>,
) -> Result<MediaAvailability, String> {
    let season_statuses =
        get_tv_season_status(db.clone(), tmdb_id, season_number, title.clone()).await?;

    if let Some(found) = season_statuses
        .into_iter()
        .find(|e| e.episode_number == episode_number)
    {
        return Ok(found.availability);
    }

    let config = get_config(&db)?;
    if let Some(path) = find_local_episode_file(
        &config.media_dir,
        tmdb_id,
        season_number,
        episode_number,
        title.as_deref(),
    ) {
        let size_bytes = fs::metadata(&path).ok().map(|m| m.len());
        return Ok(MediaAvailability {
            state: "available".to_string(),
            file_path: Some(path),
            progress: Some(100.0),
            status_text: Some("Found in local media folder".to_string()),
            size_bytes,
            arr_id: None,
        });
    }

    Ok(MediaAvailability::not_found())
}

#[tauri::command]
pub async fn request_movie_download(
    db: tauri::State<'_, Database>,
    tmdb_id: i64,
) -> Result<DownloadRequestResult, String> {
    let config = get_config(&db)?;
    if !has_arr_credentials(&config.radarr_url, &config.radarr_api_key) {
        return Err("Radarr is not configured. Open Settings and add your Radarr URL & API key.".to_string());
    }

    let client = build_client()?;
    let base = config.radarr_url.trim_end_matches('/');

    validate_arr_download_ready(&client, "Radarr", base, &config.radarr_api_key).await?;

    // 1. Check if movie is already in Radarr
    let existing: Vec<RadarrMovie> = client
        .get(format!("{base}/api/v3/movie?tmdbId={tmdb_id}"))
        .header("X-Api-Key", &config.radarr_api_key)
        .send()
        .await
        .map_err(|e| format!("Failed to reach Radarr: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Radarr returned an error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Invalid Radarr response: {e}"))?;

    if let Some(movie) = existing.into_iter().next() {
        if movie.has_file.unwrap_or(false) {
            return Ok(DownloadRequestResult {
                started: false,
                message: "Movie is already downloaded in Radarr.".to_string(),
            });
        }

        client
            .post(format!("{base}/api/v3/command"))
            .header("X-Api-Key", &config.radarr_api_key)
            .json(&json!({
                "name": "MoviesSearch",
                "movieIds": [movie.id]
            }))
            .send()
            .await
            .map_err(|e| format!("Failed to trigger Radarr search: {e}"))?
            .error_for_status()
            .map_err(|e| format!("Radarr search request failed: {e}"))?;

        return Ok(DownloadRequestResult {
            started: true,
            message: format!("Searching for '{}'...", movie.title),
        });
    }

    // 2. Fetch root folder and quality profile
    let root_folders: Vec<RootFolder> = client
        .get(format!("{base}/api/v3/rootfolder"))
        .header("X-Api-Key", &config.radarr_api_key)
        .send()
        .await
        .map_err(|e| format!("Failed to fetch Radarr root folders: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Radarr root folders error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Invalid Radarr root folders response: {e}"))?;

    let root_folder = root_folders
        .iter()
        .find(|f| f.accessible.unwrap_or(true))
        .map(|f| f.path.clone())
        .ok_or_else(|| {
            "No accessible Root Folder configured in Radarr (add /data/media/movies in Radarr Settings -> Media Management).".to_string()
        })?;

    let profiles: Vec<QualityProfile> = client
        .get(format!("{base}/api/v3/qualityprofile"))
        .header("X-Api-Key", &config.radarr_api_key)
        .send()
        .await
        .map_err(|e| format!("Failed to fetch Radarr quality profiles: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Radarr quality profiles error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Invalid Radarr quality profiles response: {e}"))?;

    let quality_profile_id = select_preferred_quality_profile_id(&profiles)
        .ok_or_else(|| "No Quality Profile configured in Radarr.".to_string())?;

    // 3. Lookup movie by TMDB ID
    let mut lookup: Value = client
        .get(format!("{base}/api/v3/movie/lookup/tmdb?tmdbId={tmdb_id}"))
        .header("X-Api-Key", &config.radarr_api_key)
        .send()
        .await
        .map_err(|e| format!("Failed to look up movie in Radarr: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Radarr movie lookup failed: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Invalid Radarr lookup payload: {e}"))?;

    let title = lookup
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("Movie")
        .to_string();

    if let Some(obj) = lookup.as_object_mut() {
        obj.insert("qualityProfileId".to_string(), json!(quality_profile_id));
        obj.insert("rootFolderPath".to_string(), json!(root_folder));
        obj.insert("monitored".to_string(), json!(true));
        obj.insert(
            "addOptions".to_string(),
            json!({ "searchForMovie": true }),
        );
    }

    client
        .post(format!("{base}/api/v3/movie"))
        .header("X-Api-Key", &config.radarr_api_key)
        .json(&lookup)
        .send()
        .await
        .map_err(|e| format!("Failed to add movie to Radarr: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Radarr rejected adding movie: {e}"))?;

    Ok(DownloadRequestResult {
        started: true,
        message: format!("Searching for '{title}'..."),
    })
}

#[tauri::command]
pub async fn request_tv_download(
    db: tauri::State<'_, Database>,
    tmdb_id: i64,
    season_number: i64,
    episode_number: Option<i64>,
) -> Result<DownloadRequestResult, String> {
    let config = get_config(&db)?;
    if !has_arr_credentials(&config.sonarr_url, &config.sonarr_api_key) {
        return Err("Sonarr is not configured. Open Settings and add your Sonarr URL & API key.".to_string());
    }

    let client = build_client()?;
    let base = config.sonarr_url.trim_end_matches('/');

    validate_arr_download_ready(&client, "Sonarr", base, &config.sonarr_api_key).await?;

    // 1. Find or add the series in Sonarr
    let series = match find_sonarr_series_by_tmdb(&client, base, &config.sonarr_api_key, tmdb_id).await {
        Some(existing) => existing,
        None => {
            let root_folders: Vec<RootFolder> = client
                .get(format!("{base}/api/v3/rootfolder"))
                .header("X-Api-Key", &config.sonarr_api_key)
                .send()
                .await
                .map_err(|e| format!("Failed to fetch Sonarr root folders: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Sonarr root folders error: {e}"))?
                .json()
                .await
                .map_err(|e| format!("Invalid Sonarr root folders response: {e}"))?;

            let root_folder = root_folders
                .iter()
                .find(|f| f.accessible.unwrap_or(true))
                .map(|f| f.path.clone())
                .ok_or_else(|| {
                    "No accessible Root Folder configured in Sonarr (add /data/media/tv in Sonarr Settings -> Media Management).".to_string()
                })?;

            let profiles: Vec<QualityProfile> = client
                .get(format!("{base}/api/v3/qualityprofile"))
                .header("X-Api-Key", &config.sonarr_api_key)
                .send()
                .await
                .map_err(|e| format!("Failed to fetch Sonarr quality profiles: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Sonarr quality profiles error: {e}"))?
                .json()
                .await
                .map_err(|e| format!("Invalid Sonarr quality profiles response: {e}"))?;

            let quality_profile_id = select_preferred_quality_profile_id(&profiles)
                .ok_or_else(|| "No Quality Profile configured in Sonarr.".to_string())?;

            let lookup_list: Vec<Value> = client
                .get(format!("{base}/api/v3/series/lookup?term=tmdb:{tmdb_id}"))
                .header("X-Api-Key", &config.sonarr_api_key)
                .send()
                .await
                .map_err(|e| format!("Failed to look up TV series in Sonarr: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Sonarr series lookup failed: {e}"))?
                .json()
                .await
                .map_err(|e| format!("Invalid Sonarr lookup response: {e}"))?;

            let mut lookup = lookup_list
                .into_iter()
                .next()
                .ok_or_else(|| format!("Series with TMDB ID {tmdb_id} was not found in Sonarr."))?;

            if let Some(obj) = lookup.as_object_mut() {
                obj.insert("qualityProfileId".to_string(), json!(quality_profile_id));
                obj.insert("rootFolderPath".to_string(), json!(root_folder));
                obj.insert("monitored".to_string(), json!(true));
                obj.insert("seasonFolder".to_string(), json!(true));
                obj.insert(
                    "addOptions".to_string(),
                    json!({
                        "monitor": "none",
                        "searchForMissingEpisodes": false,
                        "searchForCutoffUnmetEpisodes": false
                    }),
                );
            }

            client
                .post(format!("{base}/api/v3/series"))
                .header("X-Api-Key", &config.sonarr_api_key)
                .json(&lookup)
                .send()
                .await
                .map_err(|e| format!("Failed to add series to Sonarr: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Sonarr rejected adding series: {e}"))?
                .json::<SonarrSeries>()
                .await
                .map_err(|e| format!("Invalid Sonarr add-series response: {e}"))?
        }
    };

    // 2. Fetch episodes for the season
    let episodes: Vec<SonarrEpisode> = client
        .get(format!(
            "{base}/api/v3/episode?seriesId={}&seasonNumber={season_number}",
            series.id
        ))
        .header("X-Api-Key", &config.sonarr_api_key)
        .send()
        .await
        .map_err(|e| format!("Failed to fetch Sonarr episodes: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Sonarr episodes error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Invalid Sonarr episodes response: {e}"))?;

    if let Some(ep_num) = episode_number {
        let ep = episodes
            .into_iter()
            .find(|e| e.episode_number == ep_num)
            .ok_or_else(|| format!("S{season_number:02}E{ep_num:02} not found in Sonarr."))?;

        client
            .put(format!("{base}/api/v3/episode/monitor"))
            .header("X-Api-Key", &config.sonarr_api_key)
            .json(&json!({
                "episodeIds": [ep.id],
                "monitored": true
            }))
            .send()
            .await
            .map_err(|e| format!("Failed to monitor episode in Sonarr: {e}"))?
            .error_for_status()
            .map_err(|e| format!("Sonarr monitor episode error: {e}"))?;

        client
            .post(format!("{base}/api/v3/command"))
            .header("X-Api-Key", &config.sonarr_api_key)
            .json(&json!({
                "name": "EpisodeSearch",
                "episodeIds": [ep.id]
            }))
            .send()
            .await
            .map_err(|e| format!("Failed to trigger Sonarr episode search: {e}"))?
            .error_for_status()
            .map_err(|e| format!("Sonarr episode search failed: {e}"))?;

        Ok(DownloadRequestResult {
            started: true,
            message: format!(
                "Searching for '{}' S{:02}E{:02}...",
                series.title, season_number, ep_num
            ),
        })
    } else {
        let ep_ids: Vec<i64> = episodes.iter().map(|e| e.id).collect();
        if !ep_ids.is_empty() {
            client
                .put(format!("{base}/api/v3/episode/monitor"))
                .header("X-Api-Key", &config.sonarr_api_key)
                .json(&json!({
                    "episodeIds": ep_ids,
                    "monitored": true
                }))
                .send()
                .await
                .map_err(|e| format!("Failed to monitor season in Sonarr: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Sonarr monitor season error: {e}"))?;
        }

        client
            .post(format!("{base}/api/v3/command"))
            .header("X-Api-Key", &config.sonarr_api_key)
            .json(&json!({
                "name": "SeasonSearch",
                "seriesId": series.id,
                "seasonNumber": season_number
            }))
            .send()
            .await
            .map_err(|e| format!("Failed to trigger Sonarr season search: {e}"))?
            .error_for_status()
            .map_err(|e| format!("Sonarr season search failed: {e}"))?;

        Ok(DownloadRequestResult {
            started: true,
            message: format!(
                "Searching for '{}' Season {}...",
                series.title, season_number
            ),
        })
    }
}

fn extract_image(images: Option<&[ArrImage]>, cover_type: &str) -> Option<String> {
    images?
        .iter()
        .find(|img| {
            img.cover_type
                .as_deref()
                .map(|t| t.eq_ignore_ascii_case(cover_type))
                .unwrap_or(false)
        })
        .and_then(|img| img.remote_url.clone())
}

#[tauri::command]
pub async fn get_downloaded_library(
    db: tauri::State<'_, Database>,
) -> Result<Vec<LibraryItem>, String> {
    let config = get_config(&db)?;
    let client = build_client()?;
    let mut items: Vec<LibraryItem> = Vec::new();

    if has_arr_credentials(&config.radarr_url, &config.radarr_api_key) {
        let base = config.radarr_url.trim_end_matches('/');
        if let Ok(resp) = client
            .get(format!("{base}/api/v3/movie"))
            .header("X-Api-Key", &config.radarr_api_key)
            .send()
            .await
        {
            if let Ok(movies) = resp.json::<Vec<RadarrMovie>>().await {
                for m in movies {
                    if !m.has_file.unwrap_or(false) {
                        continue;
                    }
                    let poster_path = extract_image(m.images.as_deref(), "poster");
                    let backdrop_path = extract_image(m.images.as_deref(), "fanart");
                    items.push(LibraryItem {
                        id: m.tmdb_id,
                        media_type: "movie".to_string(),
                        title: m.title,
                        release_date: m.year.map(|y| y.to_string()),
                        poster_path,
                        backdrop_path,
                        overview: m.overview,
                        vote_average: None,
                    });
                }
            }
        }
    }

    if has_arr_credentials(&config.sonarr_url, &config.sonarr_api_key) {
        let base = config.sonarr_url.trim_end_matches('/');
        if let Ok(resp) = client
            .get(format!("{base}/api/v3/series"))
            .header("X-Api-Key", &config.sonarr_api_key)
            .send()
            .await
        {
            if let Ok(series_list) = resp.json::<Vec<SonarrSeries>>().await {
                for s in series_list {
                    let count = s
                        .statistics
                        .as_ref()
                        .and_then(|st| st.episode_file_count)
                        .unwrap_or(0);
                    if count <= 0 {
                        continue;
                    }
                    if let Some(tmdb_id) = s.tmdb_id {
                        let poster_path = extract_image(s.images.as_deref(), "poster");
                        let backdrop_path = extract_image(s.images.as_deref(), "fanart");
                        items.push(LibraryItem {
                            id: tmdb_id,
                            media_type: "tv".to_string(),
                            title: s.title,
                            release_date: s.year.map(|y| y.to_string()),
                            poster_path,
                            backdrop_path,
                            overview: s.overview,
                            vote_average: None,
                        });
                    }
                }
            }
        }
    }

    Ok(items)
}

#[derive(Debug, Clone, Serialize)]
pub struct ActiveDownloadItem {
    pub queue_id: i64,
    pub source: String,
    pub media_type: String,
    pub tmdb_id: Option<i64>,
    pub title: String,
    pub subtitle: Option<String>,
    pub progress: f64,
    pub size_bytes: u64,
    pub size_left_bytes: u64,
    pub download_speed_bps: Option<u64>,
    pub status: String,
    pub time_left: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DownloadedMediaItem {
    pub key: String,
    pub source: String,
    pub media_type: String,
    pub tmdb_id: Option<i64>,
    pub title: String,
    pub subtitle: Option<String>,
    pub season_number: Option<i64>,
    pub episode_number: Option<i64>,
    pub poster_path: Option<String>,
    pub file_path: Option<String>,
    pub size_bytes: Option<u64>,
    pub arr_item_id: Option<i64>,
    pub arr_file_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DownloadsOverview {
    pub active: Vec<ActiveDownloadItem>,
    pub downloaded: Vec<DownloadedMediaItem>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteMediaRequest {
    pub source: String,
    pub arr_item_id: Option<i64>,
    pub arr_file_id: Option<i64>,
    pub file_path: Option<String>,
}

fn canonical_path_key(path: &str) -> String {
    fs::canonicalize(path)
        .unwrap_or_else(|_| PathBuf::from(path))
        .to_string_lossy()
        .to_string()
}

fn safe_delete_file_in_media_dir(media_dir: &str, file_path: &str) -> Result<bool, String> {
    let target = Path::new(file_path);
    if !target.exists() {
        return Ok(false);
    }

    let canon_media = fs::canonicalize(media_dir)
        .map_err(|e| format!("Cannot resolve media directory {media_dir}: {e}"))?;
    let canon_target = fs::canonicalize(target)
        .map_err(|e| format!("Cannot resolve target file {file_path}: {e}"))?;

    if !canon_target.starts_with(&canon_media) {
        return Err(format!(
            "Refusing to delete file outside media directory: {file_path}"
        ));
    }

    fs::remove_file(&canon_target)
        .map_err(|e| format!("Failed to delete {file_path}: {e}"))?;

    // Clean up an empty parent folder if it sits strictly inside movies/ or tv/
    if let Some(parent) = canon_target.parent() {
        let movies_dir = canon_media.join("movies");
        let tv_dir = canon_media.join("tv");
        if parent != canon_media && parent != movies_dir && parent != tv_dir {
            let _ = fs::remove_dir(parent);
        }
    }

    Ok(true)
}

#[tauri::command]
pub async fn get_downloads_overview(
    db: tauri::State<'_, Database>,
) -> Result<DownloadsOverview, String> {
    let config = get_config(&db)?;
    let client = build_client()?;
    let qb_map = fetch_qbittorrent_map(&client, &config).await;

    let mut active: Vec<ActiveDownloadItem> = Vec::new();
    let mut downloaded: Vec<DownloadedMediaItem> = Vec::new();
    let mut tracked_paths: std::collections::HashSet<String> = std::collections::HashSet::new();

    // 1. Radarr queue + downloaded movies
    if has_arr_credentials(&config.radarr_url, &config.radarr_api_key) {
        let base = config.radarr_url.trim_end_matches('/');

        if let Ok(resp) = client
            .get(format!("{base}/api/v3/queue?pageSize=200&includeMovie=true"))
            .header("X-Api-Key", &config.radarr_api_key)
            .send()
            .await
        {
            if let Ok(queue) = resp.json::<QueuePage<RadarrQueueRecord>>().await {
                let mut needs_import_nudge = false;
                for rec in queue.records {
                    let live = rec
                        .download_id
                        .as_deref()
                        .and_then(|h| qb_map.get(&h.to_ascii_lowercase()));
                    if let Some(t) = live {
                        if t.progress >= 0.999 && t.amount_left == 0 {
                            needs_import_nudge = true;
                        }
                    }
                    let progress = live
                        .map(|t| (t.progress.clamp(0.0, 1.0) * 1000.0).round() / 10.0)
                        .unwrap_or_else(|| compute_queue_progress(rec.size, rec.sizeleft).unwrap_or(0.0));
                    let title = rec
                        .movie
                        .as_ref()
                        .map(|m| m.title.clone())
                        .or_else(|| rec.title.clone())
                        .unwrap_or_else(|| "Movie Download".to_string());
                    let subtitle = rec.movie.as_ref().and_then(|_| rec.title.clone());
                    let size_bytes = live
                        .map(|t| t.size.max(0) as u64)
                        .unwrap_or_else(|| rec.size.unwrap_or(0.0).max(0.0) as u64);
                    let size_left_bytes = live
                        .map(|t| t.amount_left.max(0) as u64)
                        .unwrap_or_else(|| rec.sizeleft.unwrap_or(0.0).max(0.0) as u64);
                    let download_speed_bps = live
                        .and_then(|t| if t.dlspeed > 0 { Some(t.dlspeed as u64) } else { None });
                    let status_base = live
                        .map(|t| t.state.as_str())
                        .or(rec.status.as_deref());
                    let time_left = live
                        .and_then(|t| format_eta_seconds(t.eta))
                        .or_else(|| rec.timeleft.filter(|t| !t.trim().is_empty()));

                    active.push(ActiveDownloadItem {
                        queue_id: rec.id,
                        source: "radarr".to_string(),
                        media_type: "movie".to_string(),
                        tmdb_id: rec.movie.as_ref().map(|m| m.tmdb_id),
                        title,
                        subtitle,
                        progress,
                        size_bytes,
                        size_left_bytes,
                        download_speed_bps,
                        status: format_queue_status(
                            status_base,
                            rec.status_messages.as_deref(),
                        ),
                        time_left,
                    });
                }
                if needs_import_nudge {
                    nudge_arr_import_if_ready(&client, "radarr", base, &config.radarr_api_key).await;
                }
            }
        }

        if let Ok(resp) = client
            .get(format!("{base}/api/v3/movie"))
            .header("X-Api-Key", &config.radarr_api_key)
            .send()
            .await
        {
            if let Ok(movies) = resp.json::<Vec<RadarrMovie>>().await {
                for m in movies {
                    if !m.has_file.unwrap_or(false) {
                        continue;
                    }
                    let file_path = resolve_container_path(
                        &config.media_dir,
                        m.movie_file.as_ref().and_then(|f| f.path.as_deref()),
                        m.path.as_deref(),
                        m.movie_file
                            .as_ref()
                            .and_then(|f| f.relative_path.as_deref()),
                    );
                    if let Some(ref p) = file_path {
                        tracked_paths.insert(canonical_path_key(p));
                    }
                    let size_bytes = m
                        .movie_file
                        .as_ref()
                        .and_then(|f| f.size)
                        .or_else(|| file_path.as_ref().and_then(|p| fs::metadata(p).ok().map(|md| md.len())));

                    downloaded.push(DownloadedMediaItem {
                        key: format!("radarr-movie-{}", m.id),
                        source: "radarr".to_string(),
                        media_type: "movie".to_string(),
                        tmdb_id: Some(m.tmdb_id),
                        title: m.title,
                        subtitle: m.year.map(|y| y.to_string()),
                        season_number: None,
                        episode_number: None,
                        poster_path: extract_image(m.images.as_deref(), "poster"),
                        file_path,
                        size_bytes,
                        arr_item_id: Some(m.id),
                        arr_file_id: m.movie_file.and_then(|f| f.id),
                    });
                }
            }
        }
    }

    // 2. Sonarr queue + downloaded episodes
    if has_arr_credentials(&config.sonarr_url, &config.sonarr_api_key) {
        let base = config.sonarr_url.trim_end_matches('/');

        if let Ok(resp) = client
            .get(format!(
                "{base}/api/v3/queue?pageSize=200&includeSeries=true&includeEpisode=true"
            ))
            .header("X-Api-Key", &config.sonarr_api_key)
            .send()
            .await
        {
            if let Ok(queue) = resp.json::<QueuePage<SonarrQueueRecord>>().await {
                let mut needs_import_nudge = false;
                for rec in queue.records {
                    let live = rec
                        .download_id
                        .as_deref()
                        .and_then(|h| qb_map.get(&h.to_ascii_lowercase()));
                    if let Some(t) = live {
                        if t.progress >= 0.999 && t.amount_left == 0 {
                            needs_import_nudge = true;
                        }
                    }
                    let progress = live
                        .map(|t| (t.progress.clamp(0.0, 1.0) * 1000.0).round() / 10.0)
                        .unwrap_or_else(|| compute_queue_progress(rec.size, rec.sizeleft).unwrap_or(0.0));
                    let title = rec
                        .series
                        .as_ref()
                        .map(|s| s.title.clone())
                        .or_else(|| rec.title.clone())
                        .unwrap_or_else(|| "TV Download".to_string());
                    let subtitle = match &rec.episode {
                        Some(ep) => Some(match &ep.title {
                            Some(ep_title) if !ep_title.is_empty() => format!(
                                "S{:02}E{:02} — {}",
                                ep.season_number, ep.episode_number, ep_title
                            ),
                            _ => format!("S{:02}E{:02}", ep.season_number, ep.episode_number),
                        }),
                        None => rec.title.clone(),
                    };
                    let size_bytes = live
                        .map(|t| t.size.max(0) as u64)
                        .unwrap_or_else(|| rec.size.unwrap_or(0.0).max(0.0) as u64);
                    let size_left_bytes = live
                        .map(|t| t.amount_left.max(0) as u64)
                        .unwrap_or_else(|| rec.sizeleft.unwrap_or(0.0).max(0.0) as u64);
                    let download_speed_bps = live
                        .and_then(|t| if t.dlspeed > 0 { Some(t.dlspeed as u64) } else { None });
                    let status_base = live
                        .map(|t| t.state.as_str())
                        .or(rec.status.as_deref());
                    let time_left = live
                        .and_then(|t| format_eta_seconds(t.eta))
                        .or_else(|| rec.timeleft.filter(|t| !t.trim().is_empty()));

                    active.push(ActiveDownloadItem {
                        queue_id: rec.id,
                        source: "sonarr".to_string(),
                        media_type: "tv".to_string(),
                        tmdb_id: rec.series.as_ref().and_then(|s| s.tmdb_id),
                        title,
                        subtitle,
                        progress,
                        size_bytes,
                        size_left_bytes,
                        download_speed_bps,
                        status: format_queue_status(
                            status_base,
                            rec.status_messages.as_deref(),
                        ),
                        time_left,
                    });
                }
                if needs_import_nudge {
                    nudge_arr_import_if_ready(&client, "sonarr", base, &config.sonarr_api_key).await;
                }
            }
        }

        if let Ok(resp) = client
            .get(format!("{base}/api/v3/series"))
            .header("X-Api-Key", &config.sonarr_api_key)
            .send()
            .await
        {
            if let Ok(series_list) = resp.json::<Vec<SonarrSeries>>().await {
                for s in series_list {
                    let count = s
                        .statistics
                        .as_ref()
                        .and_then(|st| st.episode_file_count)
                        .unwrap_or(0);
                    if count <= 0 {
                        continue;
                    }

                    let poster = extract_image(s.images.as_deref(), "poster");
                    if let Ok(ep_resp) = client
                        .get(format!(
                            "{base}/api/v3/episode?seriesId={}&includeEpisodeFile=true",
                            s.id
                        ))
                        .header("X-Api-Key", &config.sonarr_api_key)
                        .send()
                        .await
                    {
                        if let Ok(episodes) = ep_resp.json::<Vec<SonarrEpisode>>().await {
                            for ep in episodes {
                                if !ep.has_file.unwrap_or(false) {
                                    continue;
                                }
                                let file_path = resolve_container_path(
                                    &config.media_dir,
                                    ep.episode_file.as_ref().and_then(|f| f.path.as_deref()),
                                    s.path.as_deref(),
                                    ep.episode_file
                                        .as_ref()
                                        .and_then(|f| f.relative_path.as_deref()),
                                );
                                if let Some(ref p) = file_path {
                                    tracked_paths.insert(canonical_path_key(p));
                                }
                                let size_bytes = ep
                                    .episode_file
                                    .as_ref()
                                    .and_then(|f| f.size)
                                    .or_else(|| {
                                        file_path
                                            .as_ref()
                                            .and_then(|p| fs::metadata(p).ok().map(|md| md.len()))
                                    });
                                let subtitle = match &ep.title {
                                    Some(ep_title) if !ep_title.is_empty() => format!(
                                        "S{:02}E{:02} — {}",
                                        ep.season_number, ep.episode_number, ep_title
                                    ),
                                    _ => format!(
                                        "S{:02}E{:02}",
                                        ep.season_number, ep.episode_number
                                    ),
                                };

                                downloaded.push(DownloadedMediaItem {
                                    key: format!("sonarr-ep-{}", ep.id),
                                    source: "sonarr".to_string(),
                                    media_type: "tv".to_string(),
                                    tmdb_id: s.tmdb_id,
                                    title: s.title.clone(),
                                    subtitle: Some(subtitle),
                                    season_number: Some(ep.season_number),
                                    episode_number: Some(ep.episode_number),
                                    poster_path: poster.clone(),
                                    file_path,
                                    size_bytes,
                                    arr_item_id: Some(ep.id),
                                    arr_file_id: ep.episode_file.and_then(|f| f.id),
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    // 3. Also include any local video files inside media_dir not tracked by Radarr/Sonarr
    let base_media = Path::new(&config.media_dir);
    let mut local_files = Vec::new();
    collect_video_files(base_media, 4, &mut local_files);
    for file in local_files {
        let path_str = file.to_string_lossy().to_string();
        if tracked_paths.contains(&canonical_path_key(&path_str)) {
            continue;
        }
        let rel = file
            .strip_prefix(base_media)
            .unwrap_or(&file)
            .to_string_lossy()
            .to_string();
        let media_type = if rel.to_ascii_lowercase().starts_with("tv/") {
            "tv"
        } else {
            "movie"
        };
        let title = file
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Local Video")
            .to_string();
        let size_bytes = fs::metadata(&file).ok().map(|m| m.len());

        downloaded.push(DownloadedMediaItem {
            key: format!("local-{path_str}"),
            source: "local".to_string(),
            media_type: media_type.to_string(),
            tmdb_id: None,
            title,
            subtitle: Some(rel),
            season_number: None,
            episode_number: None,
            poster_path: None,
            file_path: Some(path_str),
            size_bytes,
            arr_item_id: None,
            arr_file_id: None,
        });
    }

    downloaded.sort_by(|a, b| {
        a.title
            .to_ascii_lowercase()
            .cmp(&b.title.to_ascii_lowercase())
            .then_with(|| a.season_number.cmp(&b.season_number))
            .then_with(|| a.episode_number.cmp(&b.episode_number))
    });

    Ok(DownloadsOverview { active, downloaded })
}

#[cfg(unix)]
fn file_dev_ino(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let md = fs::metadata(path).ok()?;
    Some((md.dev(), md.ino()))
}

#[cfg(not(unix))]
fn file_dev_ino(_path: &Path) -> Option<(u64, u64)> {
    None
}

fn resolve_torrent_host_path(media_dir: &str, content_path: &str) -> Option<PathBuf> {
    if content_path.trim().is_empty() {
        return None;
    }

    let raw = PathBuf::from(content_path);
    if raw.exists() {
        return Some(raw);
    }

    let media_path = Path::new(media_dir);
    let data_root = media_path.parent().unwrap_or(media_path);
    for prefix in ["/data/", "/downloads/"] {
        if let Some(rest) = content_path.strip_prefix(prefix) {
            let candidate = data_root.join(rest);
            if candidate.exists() {
                return Some(candidate);
            }
            let alt = media_path.join(rest);
            if alt.exists() {
                return Some(alt);
            }
        }
    }

    None
}

async fn remove_matching_qbittorrent_torrents(
    client: &Client,
    config: &AppConfig,
    target_dev_ino: Option<(u64, u64)>,
    target_file_name: Option<&str>,
) -> usize {
    let base = config.qbittorrent_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return 0;
    }

    let qb_map = fetch_qbittorrent_map(client, config).await;
    if qb_map.is_empty() {
        return 0;
    }

    let mut matched_hashes: Vec<String> = Vec::new();
    for torrent in qb_map.values() {
        let Some(host_path) = resolve_torrent_host_path(&config.media_dir, &torrent.content_path)
        else {
            continue;
        };

        let mut video_files: Vec<PathBuf> = Vec::new();
        if host_path.is_file() {
            if is_video_file(&host_path) {
                video_files.push(host_path.clone());
            }
        } else if host_path.is_dir() {
            collect_video_files(&host_path, 4, &mut video_files);
        }

        let matched = video_files.iter().any(|vf| {
            if let (Some(target_id), Some(vf_id)) = (target_dev_ino, file_dev_ino(vf)) {
                if target_id == vf_id {
                    return true;
                }
            }
            if let Some(fname) = target_file_name {
                if vf
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.eq_ignore_ascii_case(fname))
                    .unwrap_or(false)
                {
                    return true;
                }
            }
            false
        });

        // Only delete the torrent if it contains this single video file (don't wipe a multi-episode season pack when deleting 1 episode)
        if matched && video_files.len() <= 1 {
            matched_hashes.push(torrent.hash.clone());
        }
    }

    if matched_hashes.is_empty() {
        return 0;
    }

    let Ok(auth) = qbittorrent_auth_header(client, config, false).await else {
        return 0;
    };

    let hashes_param = matched_hashes.join("|");
    let body = format!(
        "hashes={}&deleteFiles=true",
        form_encode_component(&hashes_param)
    );

    let req = apply_qb_auth(
        client
            .post(format!("{base}/api/v2/torrents/delete"))
            .header("Content-Type", "application/x-www-form-urlencoded")
            .header("Origin", base)
            .header("Referer", base)
            .body(body),
        &auth,
    );

    match req.send().await {
        Ok(resp) if resp.status().is_success() => matched_hashes.len(),
        _ => 0,
    }
}

#[tauri::command]
pub async fn delete_downloaded_media(
    db: tauri::State<'_, Database>,
    request: DeleteMediaRequest,
) -> Result<String, String> {
    let config = get_config(&db)?;
    let client = build_client()?;

    // Capture inode & filename BEFORE deleting from media_dir so we can also stop seeding & delete the matching torrent in qBittorrent
    let target_dev_ino = request
        .file_path
        .as_deref()
        .and_then(|p| file_dev_ino(Path::new(p)));
    let target_file_name = request
        .file_path
        .as_deref()
        .and_then(|p| Path::new(p).file_name())
        .and_then(|n| n.to_str())
        .map(ToOwned::to_owned);

    let base_msg = match request.source.as_str() {
        "radarr" => {
            if has_arr_credentials(&config.radarr_url, &config.radarr_api_key) {
                if let Some(movie_id) = request.arr_item_id {
                    let base = config.radarr_url.trim_end_matches('/');
                    client
                        .delete(format!(
                            "{base}/api/v3/movie/{movie_id}?deleteFiles=true&addImportExclusion=false"
                        ))
                        .header("X-Api-Key", &config.radarr_api_key)
                        .send()
                        .await
                        .map_err(|e| format!("Failed to delete movie from Radarr: {e}"))?
                        .error_for_status()
                        .map_err(|e| format!("Radarr delete error: {e}"))?;
                }
            }
            if let Some(ref path) = request.file_path {
                let _ = safe_delete_file_in_media_dir(&config.media_dir, path);
            }
            "Movie deleted"
        }
        "sonarr" => {
            if has_arr_credentials(&config.sonarr_url, &config.sonarr_api_key) {
                let base = config.sonarr_url.trim_end_matches('/');
                if let Some(ep_id) = request.arr_item_id {
                    let _ = client
                        .put(format!("{base}/api/v3/episode/monitor"))
                        .header("X-Api-Key", &config.sonarr_api_key)
                        .json(&json!({
                            "episodeIds": [ep_id],
                            "monitored": false
                        }))
                        .send()
                        .await;
                }
                if let Some(file_id) = request.arr_file_id {
                    client
                        .delete(format!("{base}/api/v3/episodefile/{file_id}"))
                        .header("X-Api-Key", &config.sonarr_api_key)
                        .send()
                        .await
                        .map_err(|e| format!("Failed to delete episode from Sonarr: {e}"))?
                        .error_for_status()
                        .map_err(|e| format!("Sonarr delete error: {e}"))?;
                }
            }
            if let Some(ref path) = request.file_path {
                let _ = safe_delete_file_in_media_dir(&config.media_dir, path);
            }
            "Episode deleted"
        }
        _ => {
            let path = request
                .file_path
                .as_deref()
                .ok_or_else(|| "No file path provided for deletion.".to_string())?;
            safe_delete_file_in_media_dir(&config.media_dir, path)?;
            "Local file deleted"
        }
    };

    let removed_torrents = remove_matching_qbittorrent_torrents(
        &client,
        &config,
        target_dev_ino,
        target_file_name.as_deref(),
    )
    .await;

    if removed_torrents > 0 {
        Ok(format!("{base_msg} and stopped/removed from qBittorrent."))
    } else {
        Ok(format!("{base_msg}."))
    }
}

#[tauri::command]
pub async fn cancel_active_download(
    db: tauri::State<'_, Database>,
    source: String,
    queue_id: i64,
) -> Result<String, String> {
    let config = get_config(&db)?;
    let client = build_client()?;

    let (base, api_key) = match source.as_str() {
        "radarr" => (config.radarr_url.trim_end_matches('/'), &config.radarr_api_key),
        "sonarr" => (config.sonarr_url.trim_end_matches('/'), &config.sonarr_api_key),
        _ => return Err(format!("Unknown download source: {source}")),
    };

    if !has_arr_credentials(base, api_key) {
        return Err(format!("{source} is not configured."));
    }

    client
        .delete(format!(
            "{base}/api/v3/queue/{queue_id}?removeFromClient=true&blocklist=false"
        ))
        .header("X-Api-Key", api_key)
        .send()
        .await
        .map_err(|e| format!("Failed to cancel download in {source}: {e}"))?
        .error_for_status()
        .map_err(|e| format!("{source} cancel error: {e}"))?;

    Ok("Download canceled and removed from queue.".to_string())
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ArrReleaseQualityInner {
    name: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ArrReleaseQuality {
    quality: Option<ArrReleaseQualityInner>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ArrRelease {
    title: Option<String>,
    protocol: Option<String>,
    seeders: Option<i64>,
    size: Option<u64>,
    approved: Option<bool>,
    #[serde(default)]
    custom_format_score: i64,
    info_hash: Option<String>,
    magnet_url: Option<String>,
    download_url: Option<String>,
    full_season: Option<bool>,
    quality: Option<ArrReleaseQuality>,
}

#[derive(Debug, Clone, Deserialize)]
struct TorrServerFileStat {
    id: i64,
    path: String,
    length: u64,
}

#[derive(Debug, Clone, Deserialize)]
struct TorrServerTorrent {
    hash: Option<String>,
    stat_string: Option<String>,
    active_peers: Option<i64>,
    total_peers: Option<i64>,
    file_stats: Option<Vec<TorrServerFileStat>>,
}

fn emit_stream_status(app: &AppHandle, stage: &str, message: impl Into<String>) {
    let _ = app.emit(
        "stream:status",
        StreamStatusEvent {
            stage: stage.to_string(),
            message: message.into(),
        },
    );
}

fn is_video_filename(path_str: &str) -> bool {
    Path::new(path_str)
        .extension()
        .and_then(|e| e.to_str())
        .map(|ext| VIDEO_EXTENSIONS.iter().any(|v| v.eq_ignore_ascii_case(ext)))
        .unwrap_or(false)
}

fn is_unwanted_stream_title(title: &str) -> bool {
    let lower = title.to_ascii_lowercase();
    let norm = format!(" {} ", normalize_text(&lower));
    [
        " cam ",
        " hdcam ",
        " camrip ",
        " telesync ",
        " hdts ",
        " ts ",
        " telecine ",
        " tc ",
        " workprint ",
        " dvdscr ",
        " br disk ",
        " brdisk ",
        " 2160p ",
        " 4k ",
        " remux ",
    ]
    .iter()
    .any(|bad| norm.contains(bad))
}

fn rank_stream_releases(releases: Vec<ArrRelease>, is_tv: bool) -> Vec<ArrRelease> {
    let torrents: Vec<ArrRelease> = releases
        .into_iter()
        .filter(|r| {
            r.protocol
                .as_deref()
                .map(|p| p.eq_ignore_ascii_case("torrent"))
                .unwrap_or(false)
        })
        .filter(|r| {
            r.magnet_url
                .as_deref()
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
                || r.download_url
                    .as_deref()
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false)
                || r.info_hash
                    .as_deref()
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false)
        })
        .collect();

    let mut chosen: Vec<ArrRelease> = torrents
        .iter()
        .filter(|r| r.approved.unwrap_or(false) && r.seeders.unwrap_or(0) > 0)
        .cloned()
        .collect();

    if chosen.is_empty() {
        chosen = torrents
            .iter()
            .filter(|r| {
                r.seeders.unwrap_or(0) > 0
                    && !is_unwanted_stream_title(r.title.as_deref().unwrap_or(""))
            })
            .cloned()
            .collect();
    }

    if chosen.is_empty() {
        chosen = torrents
            .into_iter()
            .filter(|r| r.seeders.unwrap_or(0) > 0)
            .collect();
    }

    chosen.sort_by(|a, b| {
        let a_seeders = a.seeders.unwrap_or(0);
        let b_seeders = b.seeders.unwrap_or(0);
        let a_single = if is_tv && !a.full_season.unwrap_or(false) && a_seeders >= 2 {
            1
        } else {
            0
        };
        let b_single = if is_tv && !b.full_season.unwrap_or(false) && b_seeders >= 2 {
            1
        } else {
            0
        };

        let size_tier = |size: Option<u64>, full_season: bool| -> i32 {
            let bytes = size.unwrap_or(0);
            if bytes == 0 || full_season {
                return 1;
            }
            let gib = bytes / (1024 * 1024 * 1024);
            if is_tv {
                if gib <= 4 { 2 } else if gib <= 8 { 1 } else { 0 }
            } else if gib <= 8 {
                2
            } else if gib <= 16 {
                1
            } else {
                0
            }
        };

        let a_size_tier = size_tier(a.size, a.full_season.unwrap_or(false));
        let b_size_tier = size_tier(b.size, b.full_season.unwrap_or(false));

        b_single
            .cmp(&a_single)
            .then_with(|| b.custom_format_score.cmp(&a.custom_format_score))
            .then_with(|| b_size_tier.cmp(&a_size_tier))
            .then_with(|| b_seeders.cmp(&a_seeders))
    });

    chosen
}

fn select_stream_file(
    files: &[TorrServerFileStat],
    episode_target: Option<(i64, i64)>,
    is_full_season: bool,
) -> Option<TorrServerFileStat> {
    let videos: Vec<&TorrServerFileStat> = files
        .iter()
        .filter(|f| is_video_filename(&f.path))
        .collect();
    if videos.is_empty() {
        return None;
    }

    let non_sample: Vec<&TorrServerFileStat> = videos
        .iter()
        .copied()
        .filter(|f| !f.path.to_ascii_lowercase().contains("sample"))
        .collect();
    let pool = if non_sample.is_empty() {
        &videos
    } else {
        &non_sample
    };

    if let Some((season, episode)) = episode_target {
        let matched = pool
            .iter()
            .copied()
            .filter(|f| matches_episode_code(&f.path.to_ascii_lowercase(), season, episode))
            .max_by_key(|f| f.length);
        if let Some(ep_file) = matched {
            return Some(ep_file.clone());
        }
        if is_full_season {
            return None;
        }
    }

    pool.iter().copied().max_by_key(|f| f.length).cloned()
}

fn build_magnet_from_hash(info_hash: &str, title: &str) -> String {
    format!(
        "magnet:?xt=urn:btih:{}&dn={}",
        info_hash.trim(),
        form_encode_component(title)
    )
}

async fn add_link_to_torrserver(
    client: &Client,
    ts_base: &str,
    link: &str,
    title: &str,
) -> Result<String, String> {
    let resp = client
        .post(format!("{ts_base}/torrents"))
        .json(&json!({
            "action": "add",
            "link": link,
            "title": title,
            "save_to_db": false
        }))
        .send()
        .await
        .map_err(|e| format!("Failed to reach TorrServer: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("TorrServer returned HTTP {}", resp.status()));
    }

    let info: TorrServerTorrent = resp
        .json()
        .await
        .map_err(|e| format!("Invalid TorrServer response: {e}"))?;

    info.hash
        .filter(|h| !h.trim().is_empty())
        .ok_or_else(|| "TorrServer did not return a torrent hash.".to_string())
}

async fn sleep_ms(ms: u64) {
    let _ = tauri::async_runtime::spawn_blocking(move || {
        std::thread::sleep(Duration::from_millis(ms));
    })
    .await;
}

async fn resolve_via_torrserver(
    app: &AppHandle,
    client: &Client,
    ts_base: &str,
    candidates: Vec<ArrRelease>,
    episode_target: Option<(i64, i64)>,
) -> Result<StreamResolution, String> {
    if candidates.is_empty() {
        return Err("No streamable torrent releases were found from your indexers.".to_string());
    }

    let mut last_error = "Could not connect to peers for this stream.".to_string();

    for (idx, release) in candidates.into_iter().take(3).enumerate() {
        let title = release
            .title
            .clone()
            .unwrap_or_else(|| "Media Stream".to_string());
        let quality = release
            .quality
            .as_ref()
            .and_then(|q| q.quality.as_ref())
            .and_then(|q| q.name.clone());
        let seeders = release.seeders;
        let is_full_season = release.full_season.unwrap_or(false);

        let desc = match (&quality, seeders) {
            (Some(q), Some(s)) => format!("{q} • {s} seeders"),
            (Some(q), None) => q.clone(),
            (None, Some(s)) => format!("{s} seeders"),
            (None, None) => "best match".to_string(),
        };

        if idx == 0 {
            emit_stream_status(app, "connecting", format!("Found {desc} — connecting..."));
        } else {
            emit_stream_status(
                app,
                "connecting",
                format!("Trying backup stream ({desc})..."),
            );
        }

        let mut links: Vec<String> = Vec::new();
        if let Some(m) = release.magnet_url.as_deref().filter(|s| !s.trim().is_empty()) {
            links.push(m.trim().to_string());
        }
        if let Some(d) = release.download_url.as_deref().filter(|s| !s.trim().is_empty()) {
            links.push(d.trim().to_string());
        }
        if let Some(h) = release.info_hash.as_deref().filter(|s| !s.trim().is_empty()) {
            links.push(build_magnet_from_hash(h, &title));
        }

        let mut added_hash: Option<String> = None;
        for link in links {
            match add_link_to_torrserver(client, ts_base, &link, &title).await {
                Ok(h) => {
                    added_hash = Some(h);
                    break;
                }
                Err(err) => {
                    last_error = err;
                }
            }
        }

        let Some(hash) = added_hash else {
            continue;
        };

        // Wait up to 18s for TorrServer to fetch torrent metadata & file list
        let mut selected_file: Option<TorrServerFileStat> = None;
        for poll_idx in 0..36 {
            if let Ok(resp) = client
                .post(format!("{ts_base}/torrents"))
                .json(&json!({
                    "action": "get",
                    "hash": hash
                }))
                .send()
                .await
            {
                if let Ok(info) = resp.json::<TorrServerTorrent>().await {
                    if let Some(files) = info.file_stats.as_deref().filter(|f| !f.is_empty()) {
                        selected_file = select_stream_file(files, episode_target, is_full_season);
                        break;
                    }
                    if poll_idx > 0 && poll_idx % 4 == 0 {
                        let active = info.active_peers.unwrap_or(0);
                        let total = info.total_peers.unwrap_or(0);
                        if total > 0 {
                            emit_stream_status(
                                app,
                                "buffering",
                                format!("Connecting to peers ({active}/{total}) — {desc}..."),
                            );
                        } else if let Some(stat) = info.stat_string.as_deref() {
                            emit_stream_status(app, "buffering", format!("{stat} ({desc})..."));
                        }
                    }
                }
            }
            sleep_ms(500).await;
        }

        if let Some(file) = selected_file {
            let file_name = Path::new(&file.path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("video.mkv");
            let stream_url = format!(
                "{ts_base}/stream/{}?link={}&index={}&play",
                form_encode_component(file_name),
                form_encode_component(&hash),
                file.id
            );
            emit_stream_status(app, "ready", format!("Starting player ({desc})..."));
            return Ok(StreamResolution {
                stream_url,
                is_local: false,
                torrserver_hash: Some(hash),
                release_title: Some(title),
                quality,
                seeders,
                size_bytes: Some(file.length),
            });
        }

        // Timed out or episode file not in pack — clean up and try next candidate
        remove_torrserver_hash(ts_base, &hash).await;
        last_error = format!("Stream candidate '{title}' did not load video metadata in time.");
    }

    Err(last_error)
}

async fn validate_arr_indexers_ready(
    client: &Client,
    name: &str,
    base: &str,
    api_key: &str,
) -> Result<(), String> {
    if let Ok(resp) = client
        .get(format!("{base}/api/v3/indexer"))
        .header("X-Api-Key", api_key)
        .send()
        .await
    {
        if let Ok(indexers) = resp.json::<Vec<Value>>().await {
            if indexers.is_empty() {
                return Err(format!(
                    "No indexers configured in {name}. Add indexers in Prowlarr and sync with {name}."
                ));
            }
        }
    }
    Ok(())
}

async fn ensure_torrserver_ready(client: &Client, config: &AppConfig) -> Result<String, String> {
    let ts_base = config.torrserver_url.trim().trim_end_matches('/').to_string();
    if ts_base.is_empty() {
        return Err(
            "TorrServer URL is not configured. Open Settings and set TorrServer URL (default: http://localhost:8090)."
                .to_string(),
        );
    }
    match client.get(format!("{ts_base}/echo")).send().await {
        Ok(resp) if resp.status().is_success() => Ok(ts_base),
        Ok(resp) => Err(format!(
            "TorrServer at {ts_base} returned HTTP {}. Make sure the torrserver container is running.",
            resp.status()
        )),
        Err(_) => Err(format!(
            "Cannot reach TorrServer at {ts_base}. Start the torrserver Docker container (`docker compose up -d torrserver`)."
        )),
    }
}

#[tauri::command]
pub async fn resolve_movie_stream(
    app: AppHandle,
    db: tauri::State<'_, Database>,
    tmdb_id: i64,
    title: Option<String>,
    release_date: Option<String>,
) -> Result<StreamResolution, String> {
    let config = get_config(&db)?;
    let quick_client = build_client()?;

    // 1. Check if movie is already downloaded locally (instant playback!)
    if let Some(local_path) =
        find_local_movie_file(&config.media_dir, tmdb_id, title.as_deref(), release_date.as_deref())
    {
        let size_bytes = fs::metadata(&local_path).ok().map(|m| m.len());
        return Ok(StreamResolution {
            stream_url: local_path,
            is_local: true,
            torrserver_hash: None,
            release_title: title,
            quality: Some("Local".to_string()),
            seeders: None,
            size_bytes,
        });
    }

    if !has_arr_credentials(&config.radarr_url, &config.radarr_api_key) {
        return Err(
            "Radarr is not configured. Open Settings and add your Radarr URL & API key."
                .to_string(),
        );
    }

    emit_stream_status(&app, "checking", "Connecting to TorrServer...");
    let ts_base = ensure_torrserver_ready(&quick_client, &config).await?;

    let base = config.radarr_url.trim_end_matches('/');
    validate_arr_indexers_ready(&quick_client, "Radarr", base, &config.radarr_api_key).await?;

    // 2. Find or register movie in Radarr (unmonitored so qBittorrent does NOT download it)
    let existing: Vec<RadarrMovie> = quick_client
        .get(format!("{base}/api/v3/movie?tmdbId={tmdb_id}"))
        .header("X-Api-Key", &config.radarr_api_key)
        .send()
        .await
        .map_err(|e| format!("Failed to reach Radarr: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Radarr returned an error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Invalid Radarr response: {e}"))?;

    let movie_id = if let Some(movie) = existing.into_iter().next() {
        if movie.has_file.unwrap_or(false) {
            if let Some(local_path) = resolve_container_path(
                &config.media_dir,
                movie.movie_file.as_ref().and_then(|f| f.path.as_deref()),
                movie.path.as_deref(),
                movie
                    .movie_file
                    .as_ref()
                    .and_then(|f| f.relative_path.as_deref()),
            ) {
                let size_bytes = movie
                    .movie_file
                    .as_ref()
                    .and_then(|f| f.size)
                    .or_else(|| fs::metadata(&local_path).ok().map(|m| m.len()));
                return Ok(StreamResolution {
                    stream_url: local_path,
                    is_local: true,
                    torrserver_hash: None,
                    release_title: Some(movie.title),
                    quality: Some("Local".to_string()),
                    seeders: None,
                    size_bytes,
                });
            }
        }
        movie.id
    } else {
        emit_stream_status(&app, "searching", "Looking up movie in Radarr...");
        let root_folders: Vec<RootFolder> = quick_client
            .get(format!("{base}/api/v3/rootfolder"))
            .header("X-Api-Key", &config.radarr_api_key)
            .send()
            .await
            .map_err(|e| format!("Failed to fetch Radarr root folders: {e}"))?
            .error_for_status()
            .map_err(|e| format!("Radarr root folders error: {e}"))?
            .json()
            .await
            .map_err(|e| format!("Invalid Radarr root folders response: {e}"))?;

        let root_folder = root_folders
            .iter()
            .find(|f| f.accessible.unwrap_or(true))
            .map(|f| f.path.clone())
            .ok_or_else(|| {
                "No accessible Root Folder configured in Radarr (add /data/media/movies in Radarr)."
                    .to_string()
            })?;

        let profiles: Vec<QualityProfile> = quick_client
            .get(format!("{base}/api/v3/qualityprofile"))
            .header("X-Api-Key", &config.radarr_api_key)
            .send()
            .await
            .map_err(|e| format!("Failed to fetch Radarr quality profiles: {e}"))?
            .error_for_status()
            .map_err(|e| format!("Radarr quality profiles error: {e}"))?
            .json()
            .await
            .map_err(|e| format!("Invalid Radarr quality profiles response: {e}"))?;

        let quality_profile_id = select_preferred_quality_profile_id(&profiles)
            .ok_or_else(|| "No Quality Profile configured in Radarr.".to_string())?;

        let mut lookup: Value = quick_client
            .get(format!("{base}/api/v3/movie/lookup/tmdb?tmdbId={tmdb_id}"))
            .header("X-Api-Key", &config.radarr_api_key)
            .send()
            .await
            .map_err(|e| format!("Failed to look up movie in Radarr: {e}"))?
            .error_for_status()
            .map_err(|e| format!("Radarr movie lookup failed: {e}"))?
            .json()
            .await
            .map_err(|e| format!("Invalid Radarr lookup payload: {e}"))?;

        if let Some(obj) = lookup.as_object_mut() {
            obj.insert("qualityProfileId".to_string(), json!(quality_profile_id));
            obj.insert("rootFolderPath".to_string(), json!(root_folder));
            obj.insert("monitored".to_string(), json!(false));
            obj.insert(
                "addOptions".to_string(),
                json!({ "searchForMovie": false }),
            );
        }

        let created: RadarrMovie = quick_client
            .post(format!("{base}/api/v3/movie"))
            .header("X-Api-Key", &config.radarr_api_key)
            .json(&lookup)
            .send()
            .await
            .map_err(|e| format!("Failed to register movie in Radarr: {e}"))?
            .error_for_status()
            .map_err(|e| format!("Radarr rejected movie lookup: {e}"))?
            .json()
            .await
            .map_err(|e| format!("Invalid Radarr add-movie response: {e}"))?;

        created.id
    };

    // 3. Query Radarr indexers for available releases
    emit_stream_status(
        &app,
        "searching",
        "Searching for best 720p/1080p stream...",
    );
    let stream_client = build_stream_client()?;
    let releases: Vec<ArrRelease> = stream_client
        .get(format!("{base}/api/v3/release?movieId={movie_id}"))
        .header("X-Api-Key", &config.radarr_api_key)
        .send()
        .await
        .map_err(|e| format!("Failed to search releases in Radarr: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Radarr release search error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Invalid Radarr release list: {e}"))?;

    let ranked = rank_stream_releases(releases, false);
    resolve_via_torrserver(&app, &stream_client, &ts_base, ranked, None).await
}

#[tauri::command]
pub async fn resolve_tv_stream(
    app: AppHandle,
    db: tauri::State<'_, Database>,
    tmdb_id: i64,
    season_number: i64,
    episode_number: i64,
    title: Option<String>,
) -> Result<StreamResolution, String> {
    let config = get_config(&db)?;
    let quick_client = build_client()?;

    // 1. Check if episode is already downloaded locally (instant playback!)
    if let Some(local_path) = find_local_episode_file(
        &config.media_dir,
        tmdb_id,
        season_number,
        episode_number,
        title.as_deref(),
    ) {
        let size_bytes = fs::metadata(&local_path).ok().map(|m| m.len());
        return Ok(StreamResolution {
            stream_url: local_path,
            is_local: true,
            torrserver_hash: None,
            release_title: title,
            quality: Some("Local".to_string()),
            seeders: None,
            size_bytes,
        });
    }

    if !has_arr_credentials(&config.sonarr_url, &config.sonarr_api_key) {
        return Err(
            "Sonarr is not configured. Open Settings and add your Sonarr URL & API key."
                .to_string(),
        );
    }

    emit_stream_status(&app, "checking", "Connecting to TorrServer...");
    let ts_base = ensure_torrserver_ready(&quick_client, &config).await?;

    let base = config.sonarr_url.trim_end_matches('/');
    validate_arr_indexers_ready(&quick_client, "Sonarr", base, &config.sonarr_api_key).await?;

    // 2. Find or register series in Sonarr (unmonitored so qBittorrent does NOT download it)
    let series = match find_sonarr_series_by_tmdb(&quick_client, base, &config.sonarr_api_key, tmdb_id).await {
        Some(existing) => existing,
        None => {
            emit_stream_status(&app, "searching", "Looking up TV series in Sonarr...");
            let root_folders: Vec<RootFolder> = quick_client
                .get(format!("{base}/api/v3/rootfolder"))
                .header("X-Api-Key", &config.sonarr_api_key)
                .send()
                .await
                .map_err(|e| format!("Failed to fetch Sonarr root folders: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Sonarr root folders error: {e}"))?
                .json()
                .await
                .map_err(|e| format!("Invalid Sonarr root folders response: {e}"))?;

            let root_folder = root_folders
                .iter()
                .find(|f| f.accessible.unwrap_or(true))
                .map(|f| f.path.clone())
                .ok_or_else(|| {
                    "No accessible Root Folder configured in Sonarr (add /data/media/tv in Sonarr)."
                        .to_string()
                })?;

            let profiles: Vec<QualityProfile> = quick_client
                .get(format!("{base}/api/v3/qualityprofile"))
                .header("X-Api-Key", &config.sonarr_api_key)
                .send()
                .await
                .map_err(|e| format!("Failed to fetch Sonarr quality profiles: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Sonarr quality profiles error: {e}"))?
                .json()
                .await
                .map_err(|e| format!("Invalid Sonarr quality profiles response: {e}"))?;

            let quality_profile_id = select_preferred_quality_profile_id(&profiles)
                .ok_or_else(|| "No Quality Profile configured in Sonarr.".to_string())?;

            let lookup_list: Vec<Value> = quick_client
                .get(format!("{base}/api/v3/series/lookup?term=tmdb:{tmdb_id}"))
                .header("X-Api-Key", &config.sonarr_api_key)
                .send()
                .await
                .map_err(|e| format!("Failed to look up TV series in Sonarr: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Sonarr series lookup failed: {e}"))?
                .json()
                .await
                .map_err(|e| format!("Invalid Sonarr lookup response: {e}"))?;

            let mut lookup = lookup_list
                .into_iter()
                .next()
                .ok_or_else(|| format!("Series with TMDB ID {tmdb_id} was not found in Sonarr."))?;

            if let Some(obj) = lookup.as_object_mut() {
                obj.insert("qualityProfileId".to_string(), json!(quality_profile_id));
                obj.insert("rootFolderPath".to_string(), json!(root_folder));
                obj.insert("monitored".to_string(), json!(false));
                obj.insert("seasonFolder".to_string(), json!(true));
                obj.insert(
                    "addOptions".to_string(),
                    json!({
                        "monitor": "none",
                        "searchForMissingEpisodes": false,
                        "searchForCutoffUnmetEpisodes": false
                    }),
                );
            }

            quick_client
                .post(format!("{base}/api/v3/series"))
                .header("X-Api-Key", &config.sonarr_api_key)
                .json(&lookup)
                .send()
                .await
                .map_err(|e| format!("Failed to register series in Sonarr: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Sonarr rejected series lookup: {e}"))?
                .json::<SonarrSeries>()
                .await
                .map_err(|e| format!("Invalid Sonarr add-series response: {e}"))?
        }
    };

    // 3. Find the specific episode in Sonarr
    let episodes: Vec<SonarrEpisode> = quick_client
        .get(format!(
            "{base}/api/v3/episode?seriesId={}&seasonNumber={season_number}&includeEpisodeFile=true",
            series.id
        ))
        .header("X-Api-Key", &config.sonarr_api_key)
        .send()
        .await
        .map_err(|e| format!("Failed to fetch Sonarr episodes: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Sonarr episodes error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Invalid Sonarr episodes response: {e}"))?;

    let ep = episodes
        .into_iter()
        .find(|e| e.episode_number == episode_number)
        .ok_or_else(|| format!("S{season_number:02}E{episode_number:02} not found in Sonarr."))?;

    if ep.has_file.unwrap_or(false) {
        if let Some(local_path) = resolve_container_path(
            &config.media_dir,
            ep.episode_file.as_ref().and_then(|f| f.path.as_deref()),
            series.path.as_deref(),
            ep.episode_file
                .as_ref()
                .and_then(|f| f.relative_path.as_deref()),
        ) {
            let size_bytes = ep
                .episode_file
                .as_ref()
                .and_then(|f| f.size)
                .or_else(|| fs::metadata(&local_path).ok().map(|m| m.len()));
            return Ok(StreamResolution {
                stream_url: local_path,
                is_local: true,
                torrserver_hash: None,
                release_title: ep.title.or(title),
                quality: Some("Local".to_string()),
                seeders: None,
                size_bytes,
            });
        }
    }

    // 4. Search releases for this episode in Sonarr
    emit_stream_status(
        &app,
        "searching",
        format!("Searching for S{season_number:02}E{episode_number:02} stream..."),
    );
    let stream_client = build_stream_client()?;
    let releases: Vec<ArrRelease> = stream_client
        .get(format!("{base}/api/v3/release?episodeId={}", ep.id))
        .header("X-Api-Key", &config.sonarr_api_key)
        .send()
        .await
        .map_err(|e| format!("Failed to search releases in Sonarr: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Sonarr release search error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Invalid Sonarr release list: {e}"))?;

    let ranked = rank_stream_releases(releases, true);
    resolve_via_torrserver(
        &app,
        &stream_client,
        &ts_base,
        ranked,
        Some((season_number, episode_number)),
    )
    .await
}

#[tauri::command]
pub async fn stop_media_stream(
    db: tauri::State<'_, Database>,
    hash: String,
) -> Result<(), String> {
    let config = get_config(&db)?;
    remove_torrserver_hash(&config.torrserver_url, &hash).await;
    Ok(())
}
