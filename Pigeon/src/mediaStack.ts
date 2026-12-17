import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface AppConfig {
  media_dir: string;
  radarr_url: string;
  radarr_api_key: string;
  sonarr_url: string;
  sonarr_api_key: string;
  qbittorrent_url: string;
  qbittorrent_username: string;
  qbittorrent_password: string;
  torrserver_url: string;
  player_command: string;
  player_extra_args: string;
}

export type AvailabilityState =
  | "available"
  | "downloading"
  | "monitored"
  | "not_found";

export interface MediaAvailability {
  state: AvailabilityState;
  file_path: string | null;
  progress: number | null;
  status_text: string | null;
  size_bytes: number | null;
  arr_id: number | null;
}

export interface EpisodeAvailability {
  season_number: number;
  episode_number: number;
  availability: MediaAvailability;
}

export interface LibraryItem {
  id: number;
  media_type: "movie" | "tv";
  title: string;
  release_date: string | null;
  poster_path: string | null;
  backdrop_path: string | null;
  overview: string | null;
  vote_average: number | null;
}

export interface ServiceHealth {
  configured: boolean;
  reachable: boolean;
  version: string | null;
  message: string;
}

export interface StackStatus {
  media_dir_exists: boolean;
  media_dir: string;
  radarr: ServiceHealth;
  sonarr: ServiceHealth;
  qbittorrent: ServiceHealth;
  torrserver: ServiceHealth;
  player_detected: string | null;
  player_message: string;
}

export interface StreamResolution {
  stream_url: string;
  is_local: boolean;
  torrserver_hash: string | null;
  release_title: string | null;
  quality: string | null;
  seeders: number | null;
  size_bytes: number | null;
}

export interface StreamStatusEvent {
  stage: string;
  message: string;
}

export interface DownloadRequestResult {
  started: boolean;
  message: string;
}

export interface DiscoveredKeys {
  radarr_api_key: string | null;
  sonarr_api_key: string | null;
}

export interface PlayLocalMediaRequest {
  mediaId: number;
  mediaType: "movie" | "tv";
  season?: number | null;
  episode?: number | null;
  filePath: string;
  startTime?: number | null;
  title?: string | null;
  releaseDate?: string | null;
  posterPath?: string | null;
  backdropPath?: string | null;
  streamHash?: string | null;
}

export interface PlaybackResult {
  completed: boolean;
  time_watched: number;
  total_time: number;
  player_used: string;
}

const DEFAULT_CONFIG: AppConfig = {
  media_dir: "/data/media",
  radarr_url: "http://localhost:7878",
  radarr_api_key: "",
  sonarr_url: "http://localhost:8989",
  sonarr_api_key: "",
  qbittorrent_url: "http://localhost:8080",
  qbittorrent_username: "admin",
  qbittorrent_password: "",
  torrserver_url: "http://localhost:8090",
  player_command: "auto",
  player_extra_args: "",
};

const NOT_FOUND: MediaAvailability = {
  state: "not_found",
  file_path: null,
  progress: null,
  status_text: null,
  size_bytes: null,
  arr_id: null,
};

export async function getAppConfig(): Promise<AppConfig> {
  if (!isTauri()) return DEFAULT_CONFIG;
  return await invoke<AppConfig>("get_app_config");
}

export async function saveAppConfig(config: AppConfig): Promise<AppConfig> {
  if (!isTauri()) return config;
  return await invoke<AppConfig>("save_app_config", { config });
}

export async function discoverLocalArrKeys(): Promise<DiscoveredKeys> {
  if (!isTauri()) {
    return { radarr_api_key: null, sonarr_api_key: null };
  }
  return await invoke<DiscoveredKeys>("discover_local_arr_keys");
}

export async function testMediaStack(): Promise<StackStatus> {
  if (!isTauri()) {
    return {
      media_dir_exists: false,
      media_dir: DEFAULT_CONFIG.media_dir,
      radarr: {
        configured: false,
        reachable: false,
        version: null,
        message: "Requires desktop Tauri runtime",
      },
      sonarr: {
        configured: false,
        reachable: false,
        version: null,
        message: "Requires desktop Tauri runtime",
      },
      qbittorrent: {
        configured: false,
        reachable: false,
        version: null,
        message: "Requires desktop Tauri runtime",
      },
      torrserver: {
        configured: false,
        reachable: false,
        version: null,
        message: "Requires desktop Tauri runtime",
      },
      player_detected: null,
      player_message: "External system player requires Tauri runtime",
    };
  }
  return await invoke<StackStatus>("test_media_stack");
}

export async function getMovieMediaStatus(
  tmdbId: number,
  title?: string | null,
  releaseDate?: string | null,
): Promise<MediaAvailability> {
  if (!isTauri()) return NOT_FOUND;
  return await invoke<MediaAvailability>("get_movie_media_status", {
    tmdbId,
    title: title ?? null,
    releaseDate: releaseDate ?? null,
  });
}

export async function getTvSeasonStatus(
  tmdbId: number,
  seasonNumber: number,
  title?: string | null,
): Promise<EpisodeAvailability[]> {
  if (!isTauri()) return [];
  return await invoke<EpisodeAvailability[]>("get_tv_season_status", {
    tmdbId,
    seasonNumber,
    title: title ?? null,
  });
}

export async function getEpisodeMediaStatus(
  tmdbId: number,
  seasonNumber: number,
  episodeNumber: number,
  title?: string | null,
): Promise<MediaAvailability> {
  if (!isTauri()) return NOT_FOUND;
  return await invoke<MediaAvailability>("get_episode_media_status", {
    tmdbId,
    seasonNumber,
    episodeNumber,
    title: title ?? null,
  });
}

export async function requestMovieDownload(
  tmdbId: number,
): Promise<DownloadRequestResult> {
  if (!isTauri()) {
    throw new Error("Downloads require the desktop Tauri runtime.");
  }
  return await invoke<DownloadRequestResult>("request_movie_download", {
    tmdbId,
  });
}

export async function requestTvDownload(
  tmdbId: number,
  seasonNumber: number,
  episodeNumber?: number | null,
): Promise<DownloadRequestResult> {
  if (!isTauri()) {
    throw new Error("Downloads require the desktop Tauri runtime.");
  }
  return await invoke<DownloadRequestResult>("request_tv_download", {
    tmdbId,
    seasonNumber,
    episodeNumber: episodeNumber ?? null,
  });
}

export async function getDownloadedLibrary(): Promise<LibraryItem[]> {
  if (!isTauri()) return [];
  return await invoke<LibraryItem[]>("get_downloaded_library");
}

export async function playLocalMedia(
  request: PlayLocalMediaRequest,
): Promise<PlaybackResult> {
  if (!isTauri()) {
    throw new Error("Native system playback requires the Tauri desktop app.");
  }
  return await invoke<PlaybackResult>("play_local_media", { request });
}

export async function stopExternalPlayer(): Promise<void> {
  if (!isTauri()) return;
  await invoke("stop_external_player");
}

export async function resolveMovieStream(
  tmdbId: number,
  title?: string | null,
  releaseDate?: string | null,
): Promise<StreamResolution> {
  if (!isTauri()) {
    throw new Error("Streaming requires the desktop Tauri runtime.");
  }
  return await invoke<StreamResolution>("resolve_movie_stream", {
    tmdbId,
    title: title ?? null,
    releaseDate: releaseDate ?? null,
  });
}

export async function resolveTvStream(
  tmdbId: number,
  seasonNumber: number,
  episodeNumber: number,
  title?: string | null,
): Promise<StreamResolution> {
  if (!isTauri()) {
    throw new Error("Streaming requires the desktop Tauri runtime.");
  }
  return await invoke<StreamResolution>("resolve_tv_stream", {
    tmdbId,
    seasonNumber,
    episodeNumber,
    title: title ?? null,
  });
}

export async function stopMediaStream(hash: string): Promise<void> {
  if (!isTauri() || !hash) return;
  await invoke("stop_media_stream", { hash });
}

export async function listenStreamStatus(
  handler: (status: StreamStatusEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauri()) return () => {};
  return await listen<StreamStatusEvent>("stream:status", (event) => {
    handler(event.payload);
  });
}

export interface MediaTrack {
  id: number;
  label: string;
  lang: string | null;
  selected: boolean;
}

export interface PlayerStateEvent {
  playing: boolean;
  paused: boolean;
  time_pos: number;
  duration: number;
  volume: number;
  muted: boolean;
  audio_tracks: MediaTrack[];
  subtitle_tracks: MediaTrack[];
  current_aid: number | null;
  current_sid: number | null;
  player_used: string;
  ipc_connected: boolean;
}

export async function listenMpvState(
  handler: (state: PlayerStateEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauri()) return () => {};
  return await listen<PlayerStateEvent>("mpv:state", (event) => {
    handler(event.payload);
  });
}

export async function mpvTogglePause(): Promise<void> {
  if (!isTauri()) return;
  await invoke("mpv_toggle_pause");
}

export async function mpvSeek(
  seconds: number,
  mode: "relative" | "absolute" = "relative",
): Promise<void> {
  if (!isTauri()) return;
  await invoke("mpv_seek", { seconds, mode });
}

export async function mpvSetVolume(volume: number): Promise<void> {
  if (!isTauri()) return;
  await invoke("mpv_set_volume", { volume });
}

export async function mpvToggleMute(): Promise<void> {
  if (!isTauri()) return;
  await invoke("mpv_toggle_mute");
}

export async function mpvSetAudioTrack(id: number): Promise<void> {
  if (!isTauri()) return;
  await invoke("mpv_set_audio_track", { id });
}

export async function mpvSetSubtitleTrack(id: number | null): Promise<void> {
  if (!isTauri()) return;
  await invoke("mpv_set_subtitle_track", { id });
}

export interface ActiveDownloadItem {
  queue_id: number;
  source: "radarr" | "sonarr" | string;
  media_type: "movie" | "tv" | string;
  tmdb_id: number | null;
  title: string;
  subtitle: string | null;
  progress: number;
  size_bytes: number;
  size_left_bytes: number;
  download_speed_bps: number | null;
  status: string;
  time_left: string | null;
}

export interface DownloadedMediaItem {
  key: string;
  source: "radarr" | "sonarr" | "local" | string;
  media_type: "movie" | "tv" | string;
  tmdb_id: number | null;
  title: string;
  subtitle: string | null;
  season_number: number | null;
  episode_number: number | null;
  poster_path: string | null;
  file_path: string | null;
  size_bytes: number | null;
  arr_item_id: number | null;
  arr_file_id: number | null;
}

export interface DownloadsOverview {
  active: ActiveDownloadItem[];
  downloaded: DownloadedMediaItem[];
}

export interface DeleteMediaRequest {
  source: string;
  arrItemId?: number | null;
  arrFileId?: number | null;
  filePath?: string | null;
}

export async function getDownloadsOverview(): Promise<DownloadsOverview> {
  if (!isTauri()) return { active: [], downloaded: [] };
  return await invoke<DownloadsOverview>("get_downloads_overview");
}

export async function deleteDownloadedMedia(
  request: DeleteMediaRequest,
): Promise<string> {
  if (!isTauri()) {
    throw new Error("Deleting files requires the desktop Tauri runtime.");
  }
  return await invoke<string>("delete_downloaded_media", { request });
}

export async function cancelActiveDownload(
  source: string,
  queueId: number,
): Promise<string> {
  if (!isTauri()) {
    throw new Error("Canceling downloads requires the desktop Tauri runtime.");
  }
  return await invoke<string>("cancel_active_download", { source, queueId });
}

const FRIENDLY_STATUS_MAP: Record<string, string> = {
  downloading: "Downloading",
  forceddl: "Downloading",
  metadl: "Fetching download info",
  stalleddl: "Waiting for peers",
  queueddl: "Queued",
  checkingdl: "Verifying file",
  checkingup: "Verifying file",
  checkingresumedata: "Verifying file",
  allocating: "Preparing storage",
  uploading: "Finishing up",
  stalledup: "Finishing up",
  forcedup: "Finishing up",
  queuedup: "Finishing up",
  completed: "Finishing up",
  pauseddl: "Paused",
  stoppeddl: "Paused",
  warning: "Needs attention",
  delay: "Waiting for release",
};

export function formatFriendlyEta(rawEta: string | null | undefined): string {
  if (!rawEta) return "";
  const trimmed = rawEta.trim();
  const match = trimmed.match(/^(\d+):(\d{2})(?::(\d{2}))?$/);
  if (!match) return trimmed;

  const p1 = Number(match[1]);
  const p2 = Number(match[2]);
  const p3 = match[3] != null ? Number(match[3]) : null;

  if (p3 != null) {
    if (p1 > 0) return `${p1}h ${p2}m`;
    if (p2 > 0) return `${p2}m ${p3}s`;
    return `${p3}s`;
  }
  if (p1 > 0) return `${p1}m ${p2}s`;
  return `${p2}s`;
}

export function formatFriendlyStatus(raw: string | null | undefined): string {
  if (!raw) return "";
  let text = raw.trim();

  // Humanize trailing "(00:12:34 left)" if present
  text = text.replace(/\(([0-9:]+)\s+left\)/i, (_full, eta: string) => {
    const nice = formatFriendlyEta(eta);
    return nice ? `(${nice} left)` : "";
  });

  // Split optional "status — detail" or "status (eta)"
  const dashIdx = text.indexOf(" — ");
  const headAndParen = dashIdx >= 0 ? text.slice(0, dashIdx) : text;
  const tail = dashIdx >= 0 ? text.slice(dashIdx) : "";

  const parenIdx = headAndParen.indexOf(" (");
  const rawHead = (parenIdx >= 0 ? headAndParen.slice(0, parenIdx) : headAndParen).trim();
  const paren = parenIdx >= 0 ? headAndParen.slice(parenIdx) : "";

  const friendlyHead =
    FRIENDLY_STATUS_MAP[rawHead.toLowerCase()] ?? rawHead;

  return `${friendlyHead}${paren}${tail}`.trim();
}
