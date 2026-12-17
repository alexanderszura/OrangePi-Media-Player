import { useLocation, useNavigate, useParams } from "react-router-dom";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  FaArrowLeft,
  FaBackwardStep,
  FaClosedCaptioning,
  FaDownload,
  FaForwardStep,
  FaGear,
  FaLanguage,
  FaPause,
  FaPlay,
  FaVolumeHigh,
  FaVolumeXmark,
} from "react-icons/fa6";
import { useDataProvider, WatchMetadata } from "../../dataContext";
import { fetchTitleInfo } from "../../api";
import {
  MediaAvailability,
  PlayerStateEvent,
  getEpisodeMediaStatus,
  getMovieMediaStatus,
  listenMpvState,
  mpvSeek,
  mpvSetAudioTrack,
  mpvSetSubtitleTrack,
  mpvSetVolume,
  mpvToggleMute,
  mpvTogglePause,
  playLocalMedia,
  requestMovieDownload,
  requestTvDownload,
  stopExternalPlayer,
} from "../../mediaStack";
import "../../styles/play.css";

interface PlayProps {
  type: "tv" | "movie";
}

type PlayState =
  | {
      type: "movie";
      id: number;
    }
  | {
      type: "tv";
      id: number;
      season: number;
      episode: number;
    };

type PlaybackPhase = "resolving" | "playing" | "unavailable" | "error";

function formatTime(totalSeconds: number): string {
  if (!Number.isFinite(totalSeconds) || totalSeconds <= 0) return "0:00";
  const sec = Math.floor(totalSeconds);
  const hours = Math.floor(sec / 3600);
  const mins = Math.floor((sec % 3600) / 60);
  const rem = sec % 60;
  if (hours > 0) {
    return `${hours}:${String(mins).padStart(2, "0")}:${String(rem).padStart(2, "0")}`;
  }
  return `${mins}:${String(rem).padStart(2, "0")}`;
}

function usePlayState(type: "tv" | "movie"): PlayState | null {
  const { id, season, episode } = useParams<{
    id: string;
    season?: string;
    episode?: string;
  }>();

  return useMemo(() => {
    const parsedId = Number(id);
    if (!id || Number.isNaN(parsedId)) return null;

    if (type === "movie") {
      return { type: "movie", id: parsedId };
    }

    const parsedSeason = Number(season);
    const parsedEpisode = Number(episode);
    if (
      season != null &&
      episode != null &&
      !Number.isNaN(parsedSeason) &&
      !Number.isNaN(parsedEpisode)
    ) {
      return {
        type: "tv",
        id: parsedId,
        season: parsedSeason,
        episode: parsedEpisode,
      };
    }

    return null;
  }, [type, id, season, episode]);
}

async function setWindowHudMode(enabled: boolean) {
  if (enabled) {
    document.documentElement.classList.add("hud-transparent");
    document.body.classList.add("hud-transparent");
  } else {
    document.documentElement.classList.remove("hud-transparent");
    document.body.classList.remove("hud-transparent");
  }

  if (!isTauri()) return;
  try {
    const win = getCurrentWindow();
    await win.setAlwaysOnTop(enabled);
    if (enabled) {
      await win.setFocus();
    }
  } catch {
    // Gracefully ignore on compositors that restrict always-on-top
  }
}

export default function Play({ type }: PlayProps) {
  const { getWatched } = useDataProvider();
  const navigate = useNavigate();
  const playState = usePlayState(type);
  const location = useLocation();
  const locationState = location.state as
    | { continue?: boolean; filePath?: string }
    | null;

  const shouldContinue = locationState?.continue ?? true;
  const passedFilePath = locationState?.filePath;

  const [phase, setPhase] = useState<PlaybackPhase>("resolving");
  const [titleLabel, setTitleLabel] = useState<string>("Loading...");
  const [availability, setAvailability] = useState<MediaAvailability | null>(null);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [downloadBusy, setDownloadBusy] = useState(false);
  const [downloadNotice, setDownloadNotice] = useState<string | null>(null);

  // Live mpv IPC HUD state
  const [playerState, setPlayerState] = useState<PlayerStateEvent | null>(null);
  const [hudVisible, setHudVisible] = useState(true);
  const [scrubValue, setScrubValue] = useState<number | null>(null);

  const launchedRef = useRef(false);
  const metadataRef = useRef<WatchMetadata | undefined>(undefined);
  const hideTimerRef = useRef<number | null>(null);

  const wakeHud = useCallback(
    (keepOpen = false) => {
      setHudVisible(true);
      if (hideTimerRef.current != null) {
        window.clearTimeout(hideTimerRef.current);
        hideTimerRef.current = null;
      }
      if (!keepOpen) {
        hideTimerRef.current = window.setTimeout(() => {
          setHudVisible(false);
        }, 3500);
      }
    },
    []
  );

  // Subscribe to live mpv IPC events from Rust
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void listenMpvState((nextState) => {
      setPlayerState(nextState);
    }).then((fn) => {
      unlisten = fn;
    });

    return () => {
      unlisten?.();
    };
  }, []);

  // Keep HUD visible whenever paused
  useEffect(() => {
    if (phase !== "playing") return;
    if (playerState?.paused) {
      wakeHud(true);
    } else {
      wakeHud(false);
    }
  }, [phase, playerState?.paused, wakeHud]);

  // Toggle transparent always-on-top HUD window while playing
  useEffect(() => {
    if (phase !== "playing") {
      void setWindowHudMode(false);
      return;
    }

    void setWindowHudMode(true);
    // Re-assert overlay focus right after mpv creates its native window
    const raiseTimer = window.setTimeout(() => {
      void setWindowHudMode(true);
    }, 650);

    return () => {
      window.clearTimeout(raiseTimer);
      void setWindowHudMode(false);
    };
  }, [phase]);

  const handleStopAndExit = useCallback(async () => {
    await stopExternalPlayer();
    await setWindowHudMode(false);
    navigate(-1);
  }, [navigate]);

  // Keyboard & remote controls when the transparent HUD is active
  useEffect(() => {
    if (phase !== "playing") return;

    const onKeyDown = (e: KeyboardEvent) => {
      wakeHud(Boolean(playerState?.paused));

      switch (e.key) {
        case "Escape":
        case "Backspace":
          e.preventDefault();
          void handleStopAndExit();
          break;
        case " ":
        case "k":
        case "K":
          e.preventDefault();
          void mpvTogglePause();
          break;
        case "Enter": {
          const active = document.activeElement as HTMLElement | null;
          if (!active || active === document.body) {
            e.preventDefault();
            void mpvTogglePause();
          }
          break;
        }
        case "ArrowLeft":
          e.preventDefault();
          void mpvSeek(-10, "relative");
          break;
        case "ArrowRight":
          e.preventDefault();
          void mpvSeek(10, "relative");
          break;
        case "ArrowUp":
          e.preventDefault();
          void mpvSetVolume((playerState?.volume ?? 100) + 5);
          break;
        case "ArrowDown":
          e.preventDefault();
          void mpvSetVolume((playerState?.volume ?? 100) - 5);
          break;
        case "m":
        case "M":
          e.preventDefault();
          void mpvToggleMute();
          break;
        default:
          break;
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [phase, playerState?.paused, playerState?.volume, wakeHud, handleStopAndExit]);

  const launchNativePlayer = useCallback(
    async (
      state: PlayState,
      filePath: string,
      startTime: number,
      meta?: WatchMetadata
    ) => {
      setPhase("playing");
      setErrorMessage(null);
      wakeHud(false);

      try {
        await playLocalMedia({
          mediaId: state.id,
          mediaType: state.type,
          season: state.type === "tv" ? state.season : null,
          episode: state.type === "tv" ? state.episode : null,
          filePath,
          startTime: startTime > 5 ? startTime : 0,
          title: meta?.title ?? null,
          releaseDate: meta?.release_date ?? null,
          posterPath: meta?.poster_path ?? null,
          backdropPath: meta?.backdrop_path ?? null,
        });
        await setWindowHudMode(false);
        navigate(-1);
      } catch (err) {
        await setWindowHudMode(false);
        setPhase("error");
        setErrorMessage(String(err));
      }
    },
    [navigate, wakeHud]
  );

  const resolveAndPlay = useCallback(async () => {
    if (!playState) return;
    setPhase("resolving");
    setErrorMessage(null);

    try {
      const mediaId = {
        id: playState.id,
        season: playState.type === "tv" ? playState.season : null,
        episode: playState.type === "tv" ? playState.episode : null,
      };

      const [progress, details] = await Promise.all([
        getWatched(mediaId),
        fetchTitleInfo(playState.type, playState.id).catch(() => null),
      ]);

      const nextMeta: WatchMetadata | undefined = details
        ? {
            title: details.title,
            release_date: details.release_date,
            poster_path: details.poster_path,
            backdrop_path: details.backdrop_path,
          }
        : undefined;
      metadataRef.current = nextMeta;

      if (details) {
        setTitleLabel(
          playState.type === "tv"
            ? `${details.title} — S${String(playState.season).padStart(2, "0")}E${String(playState.episode).padStart(2, "0")}`
            : details.title
        );
      } else {
        setTitleLabel(
          playState.type === "tv"
            ? `S${String(playState.season).padStart(2, "0")}E${String(playState.episode).padStart(2, "0")}`
            : "Movie"
        );
      }

      const startTime =
        shouldContinue && progress && progress.time_watched < progress.total_time
          ? progress.time_watched
          : 0;

      if (passedFilePath) {
        await launchNativePlayer(playState, passedFilePath, startTime, nextMeta);
        return;
      }

      const status =
        playState.type === "movie"
          ? await getMovieMediaStatus(
              playState.id,
              details?.title,
              details?.release_date
            )
          : await getEpisodeMediaStatus(
              playState.id,
              playState.season,
              playState.episode,
              details?.title
            );

      setAvailability(status);

      if (status.state === "available" && status.file_path) {
        await launchNativePlayer(playState, status.file_path, startTime, nextMeta);
      } else {
        setPhase("unavailable");
      }
    } catch (err) {
      setPhase("error");
      setErrorMessage(String(err));
    }
  }, [playState, getWatched, shouldContinue, passedFilePath, launchNativePlayer]);

  useEffect(() => {
    if (!playState || launchedRef.current) return;
    launchedRef.current = true;
    void resolveAndPlay();

    return () => {
      if (hideTimerRef.current != null) {
        window.clearTimeout(hideTimerRef.current);
      }
      void stopExternalPlayer();
      void setWindowHudMode(false);
    };
  }, [playState, resolveAndPlay]);

  // Poll status while waiting for an active download on this screen
  useEffect(() => {
    if (
      phase !== "unavailable" ||
      !playState ||
      (availability?.state !== "downloading" && availability?.state !== "monitored")
    ) {
      return;
    }

    const timer = window.setInterval(async () => {
      try {
        const status =
          playState.type === "movie"
            ? await getMovieMediaStatus(
                playState.id,
                metadataRef.current?.title,
                metadataRef.current?.release_date
              )
            : await getEpisodeMediaStatus(
                playState.id,
                playState.season,
                playState.episode,
                metadataRef.current?.title
              );
        setAvailability(status);
      } catch {
        // Ignore transient poll errors
      }
    }, 4000);

    return () => window.clearInterval(timer);
  }, [phase, playState, availability?.state]);

  const handleRequestDownload = async () => {
    if (!playState) return;
    setDownloadBusy(true);
    setDownloadNotice(null);
    try {
      const res =
        playState.type === "movie"
          ? await requestMovieDownload(playState.id)
          : await requestTvDownload(playState.id, playState.season, playState.episode);
      setDownloadNotice(res.message);
      setAvailability({
        state: "monitored",
        file_path: null,
        progress: null,
        status_text: "Searching / waiting for release",
        size_bytes: null,
        arr_id: null,
      });
    } catch (err) {
      setDownloadNotice(String(err));
    } finally {
      setDownloadBusy(false);
    }
  };

  const handleCycleAudio = () => {
    const tracks = playerState?.audio_tracks ?? [];
    if (tracks.length === 0) return;
    const idx = tracks.findIndex((t) => t.id === playerState?.current_aid);
    const next = tracks[(idx + 1) % tracks.length];
    if (next) {
      void mpvSetAudioTrack(next.id);
    }
  };

  const handleCycleSubtitles = () => {
    const tracks = playerState?.subtitle_tracks ?? [];
    if (tracks.length === 0) return;
    if (playerState?.current_sid == null) {
      void mpvSetSubtitleTrack(tracks[0].id);
      return;
    }
    const idx = tracks.findIndex((t) => t.id === playerState.current_sid);
    if (idx === -1 || idx === tracks.length - 1) {
      void mpvSetSubtitleTrack(null);
    } else {
      void mpvSetSubtitleTrack(tracks[idx + 1].id);
    }
  };

  if (!playState) {
    return (
      <div className="player player--native">
        <div className="player__card">
          <h2>Invalid Play URL</h2>
          <button
            type="button"
            className="player__action-btn"
            onClick={() => navigate(-1)}
          >
            <FaArrowLeft /> Go Back
          </button>
        </div>
      </div>
    );
  }

  // Option B: Transparent fullscreen HUD overlaid over hardware-decoded mpv
  if (phase === "playing") {
    const duration = playerState?.duration ?? 0;
    const currentTime = scrubValue ?? playerState?.time_pos ?? 0;
    const paused = playerState?.paused ?? false;
    const muted = playerState?.muted ?? false;
    const volume = Math.round(playerState?.volume ?? 100);
    const activeAudio = playerState?.audio_tracks.find(
      (t) => t.id === playerState?.current_aid
    );
    const activeSub = playerState?.subtitle_tracks.find(
      (t) => t.id === playerState?.current_sid
    );

    return (
      <div
        className={`player player--hud ${hudVisible ? "" : "player--controls-hidden"}`}
        onMouseMove={() => wakeHud(paused)}
        onClick={() => {
          wakeHud(!paused);
          void mpvTogglePause();
        }}
      >
        <div className="player__scrim player__scrim--top" />
        <div className="player__scrim player__scrim--bottom" />

        <div
          className="player__top-bar"
          onClick={(e) => e.stopPropagation()}
        >
          <button
            type="button"
            className="player__back-button"
            aria-label="Stop and return"
            onClick={() => void handleStopAndExit()}
          >
            <FaArrowLeft />
          </button>
          <h1 className="player__hud-title">{titleLabel}</h1>
        </div>

        {paused && (
          <div className="player__center-badge" aria-hidden="true">
            <FaPlay />
          </div>
        )}

        <div
          className="player__bottom-bar"
          onClick={(e) => e.stopPropagation()}
        >
          <div className="player__timeline">
            <span className="player__time">{formatTime(currentTime)}</span>
            <input
              type="range"
              className="player__scrubber"
              aria-label="Seek timeline"
              min={0}
              max={Math.max(1, Math.floor(duration))}
              value={Math.min(Math.floor(currentTime), Math.max(1, Math.floor(duration)))}
              onChange={(e) => setScrubValue(Number(e.target.value))}
              onMouseUp={(e) => {
                const target = Number((e.target as HTMLInputElement).value);
                setScrubValue(null);
                void mpvSeek(target, "absolute");
              }}
              onKeyUp={(e) => {
                const target = Number((e.target as HTMLInputElement).value);
                setScrubValue(null);
                void mpvSeek(target, "absolute");
              }}
            />
            <span className="player__time">{formatTime(duration)}</span>
          </div>

          <div className="player__controls-row">
            <div className="player__controls-group">
              <button
                type="button"
                className="player__hud-btn"
                aria-label="Rewind 10 seconds"
                onClick={() => void mpvSeek(-10, "relative")}
              >
                <FaBackwardStep /> -10s
              </button>

              <button
                type="button"
                className="player__hud-btn player__hud-btn--primary"
                aria-label={paused ? "Resume playback" : "Pause playback"}
                onClick={() => void mpvTogglePause()}
              >
                {paused ? <FaPlay /> : <FaPause />}
                {paused ? "Play" : "Pause"}
              </button>

              <button
                type="button"
                className="player__hud-btn"
                aria-label="Forward 10 seconds"
                onClick={() => void mpvSeek(10, "relative")}
              >
                +10s <FaForwardStep />
              </button>
            </div>

            <div className="player__controls-group">
              <button
                type="button"
                className="player__hud-btn"
                aria-label={muted ? "Unmute" : "Mute"}
                onClick={() => void mpvToggleMute()}
              >
                {muted ? <FaVolumeXmark /> : <FaVolumeHigh />}
                {muted ? "Muted" : `${volume}%`}
              </button>

              {(playerState?.audio_tracks.length ?? 0) > 1 && (
                <button
                  type="button"
                  className="player__hud-btn"
                  aria-label="Cycle audio track"
                  onClick={handleCycleAudio}
                >
                  <FaLanguage /> {activeAudio?.label ?? "Audio"}
                </button>
              )}

              {(playerState?.subtitle_tracks.length ?? 0) > 0 && (
                <button
                  type="button"
                  className="player__hud-btn"
                  aria-label="Cycle subtitles"
                  onClick={handleCycleSubtitles}
                >
                  <FaClosedCaptioning /> {activeSub ? activeSub.label : "Subs: Off"}
                </button>
              )}
            </div>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="player player--native">
      <div className="player__card">
        <span className="eyebrow">Native System Video Player</span>
        <h1 className="player__title">{titleLabel}</h1>

        {phase === "resolving" && (
          <div className="player__status-row">
            <span className="loading-spinner" />
            <span>Locating local media file...</span>
          </div>
        )}

        {phase === "unavailable" && (
          <>
            {availability?.state === "available" && availability.file_path ? (
              <>
                <p className="player__subtitle">
                  Download completed and ready to play!
                </p>
                <div className="player__actions">
                  <button
                    type="button"
                    className="player__action-btn player__action-btn--primary"
                    onClick={() =>
                      launchNativePlayer(
                        playState,
                        availability.file_path!,
                        0,
                        metadataRef.current
                      )
                    }
                  >
                    <FaPlay /> Play Now
                  </button>
                  <button
                    type="button"
                    className="player__action-btn"
                    onClick={() => navigate(-1)}
                  >
                    <FaArrowLeft /> Back
                  </button>
                </div>
              </>
            ) : (
              <>
                <p className="player__subtitle">
                  {availability?.state === "downloading"
                    ? `Downloading via ${playState.type === "movie" ? "Radarr" : "Sonarr"}${
                        availability.progress != null
                          ? ` (${availability.progress.toFixed(1)}%)`
                          : ""
                      }${availability.status_text ? ` — ${availability.status_text}` : ""}`
                    : availability?.state === "monitored"
                      ? `Monitored in ${playState.type === "movie" ? "Radarr" : "Sonarr"} — waiting for download to finish.`
                      : "This title isn't downloaded to your media folder yet."}
                </p>

                {availability?.state === "downloading" &&
                  availability.progress != null && (
                    <div className="player__progress-bar">
                      <div
                        className="player__progress-fill"
                        style={{ width: `${availability.progress}%` }}
                      />
                    </div>
                  )}

                {downloadNotice && (
                  <p className="player__notice">{downloadNotice}</p>
                )}

                <div className="player__actions">
                  {availability?.state !== "downloading" && (
                    <button
                      type="button"
                      className="player__action-btn player__action-btn--primary"
                      onClick={handleRequestDownload}
                      disabled={downloadBusy}
                    >
                      <FaDownload />
                      {downloadBusy
                        ? "Requesting..."
                        : `Download via ${playState.type === "movie" ? "Radarr" : "Sonarr"}`}
                    </button>
                  )}

                  <button
                    type="button"
                    className="player__action-btn"
                    onClick={() => navigate("/settings")}
                  >
                    <FaGear /> Settings
                  </button>

                  <button
                    type="button"
                    className="player__action-btn"
                    onClick={() => navigate(-1)}
                  >
                    <FaArrowLeft /> Back
                  </button>
                </div>
              </>
            )}
          </>
        )}

        {phase === "error" && (
          <>
            <p className="player__error">
              {errorMessage ?? "Failed to launch external media player."}
            </p>
            <div className="player__actions">
              <button
                type="button"
                className="player__action-btn player__action-btn--primary"
                onClick={() => {
                  launchedRef.current = false;
                  void resolveAndPlay();
                }}
              >
                <FaPlay /> Retry
              </button>
              <button
                type="button"
                className="player__action-btn"
                onClick={() => navigate("/settings")}
              >
                <FaGear /> Settings
              </button>
              <button
                type="button"
                className="player__action-btn"
                onClick={() => navigate(-1)}
              >
                <FaArrowLeft /> Back
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
