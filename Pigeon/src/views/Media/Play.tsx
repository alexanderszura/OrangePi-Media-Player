import { useLocation, useNavigate, useParams } from "react-router-dom";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  FaArrowLeft,
  FaDownload,
  FaGear,
  FaPlay,
  FaStop,
} from "react-icons/fa6";
import { useDataProvider, WatchMetadata } from "../../dataContext";
import { fetchTitleInfo } from "../../api";
import {
  MediaAvailability,
  PlayerStateEvent,
  formatFriendlyStatus,
  getEpisodeMediaStatus,
  getMovieMediaStatus,
  listenMpvState,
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
  const [playerState, setPlayerState] = useState<PlayerStateEvent | null>(null);

  const launchedRef = useRef(false);
  const metadataRef = useRef<WatchMetadata | undefined>(undefined);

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

  const launchNativePlayer = useCallback(
    async (
      state: PlayState,
      filePath: string,
      startTime: number,
      meta?: WatchMetadata
    ) => {
      setPhase("playing");
      setErrorMessage(null);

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
        navigate(-1);
      } catch (err) {
        setPhase("error");
        setErrorMessage(String(err));
      }
    },
    [navigate]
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
      void stopExternalPlayer();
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

  return (
    <div className="player player--native">
      <div className="player__card">
        <span className="eyebrow">Native Hardware Video Player (mpv)</span>
        <h1 className="player__title">{titleLabel}</h1>

        {phase === "resolving" && (
          <div className="player__status-row">
            <span className="loading-spinner" />
            <span>Locating local media file...</span>
          </div>
        )}

        {phase === "playing" && (
          <>
            <p className="player__subtitle">
              Playing fullscreen in mpv. Controls: Left/Right (±10s), Shift+Left/Right (±1m),
              Space/Enter (Play/Pause), Up/Down (Volume), A (Audio), S (Subtitles), O (Progress Bar),
              Esc/Backspace (Return).
            </p>
            {playerState && playerState.duration > 0 && (
              <p className="player__notice">
                {playerState.paused ? "Paused" : "Playing"} — {formatTime(playerState.time_pos)} /{" "}
                {formatTime(playerState.duration)}
              </p>
            )}
            <div className="player__actions">
              <button
                type="button"
                className="player__action-btn player__action-btn--primary"
                onClick={async () => {
                  await stopExternalPlayer();
                  navigate(-1);
                }}
              >
                <FaStop /> Stop &amp; Return
              </button>
            </div>
          </>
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
                    ? (availability.progress ?? 0) >= 99.5
                      ? "Finishing up — getting your video ready to play..."
                      : `${formatFriendlyStatus(availability.status_text) || "Downloading"}${
                          availability.progress != null && availability.progress > 0
                            ? ` (${Math.round(availability.progress)}%)`
                            : ""
                        }`
                    : availability?.state === "monitored"
                      ? `Searching for ${playState.type === "movie" ? "movie" : "episode"} — looking for a 720p/1080p release...`
                      : "This title isn't downloaded yet."}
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
