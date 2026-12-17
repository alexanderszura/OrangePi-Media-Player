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
  PlayerStateEvent,
  StreamResolution,
  listenMpvState,
  listenStreamStatus,
  playLocalMedia,
  requestMovieDownload,
  requestTvDownload,
  resolveMovieStream,
  resolveTvStream,
  stopExternalPlayer,
  stopMediaStream,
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

type PlaybackPhase = "resolving" | "playing" | "error";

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
  const [streamStatusText, setStreamStatusText] = useState<string>(
    "Searching for best 720p/1080p stream..."
  );
  const [streamInfo, setStreamInfo] = useState<StreamResolution | null>(null);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [downloadBusy, setDownloadBusy] = useState(false);
  const [downloadNotice, setDownloadNotice] = useState<string | null>(null);
  const [playerState, setPlayerState] = useState<PlayerStateEvent | null>(null);

  const runIdRef = useRef(0);
  const playerStartedRef = useRef(false);
  const activeStreamHashRef = useRef<string | null>(null);
  const metadataRef = useRef<WatchMetadata | undefined>(undefined);

  useEffect(() => {
    let disposed = false;
    let unlistenMpv: (() => void) | undefined;
    let unlistenStream: (() => void) | undefined;
    void listenMpvState((nextState) => {
      if (!disposed) setPlayerState(nextState);
    }).then((fn) => {
      if (disposed) {
        fn();
      } else {
        unlistenMpv = fn;
      }
    });
    void listenStreamStatus((status) => {
      if (!disposed) setStreamStatusText(status.message);
    }).then((fn) => {
      if (disposed) {
        fn();
      } else {
        unlistenStream = fn;
      }
    });

    return () => {
      disposed = true;
      unlistenMpv?.();
      unlistenStream?.();
    };
  }, []);

  const launchNativePlayer = useCallback(
    async (
      runId: number,
      state: PlayState,
      filePath: string,
      startTime: number,
      meta?: WatchMetadata,
      streamHash?: string | null
    ) => {
      if (runIdRef.current !== runId) {
        if (streamHash) void stopMediaStream(streamHash);
        return;
      }

      setPhase("playing");
      setErrorMessage(null);
      playerStartedRef.current = true;
      activeStreamHashRef.current = streamHash ?? null;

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
          streamHash: streamHash ?? null,
        });
        playerStartedRef.current = false;
        activeStreamHashRef.current = null;
        if (runIdRef.current === runId) {
          navigate(-1);
        }
      } catch (err) {
        playerStartedRef.current = false;
        if (streamHash) {
          void stopMediaStream(streamHash);
        }
        activeStreamHashRef.current = null;
        if (runIdRef.current === runId) {
          setPhase("error");
          setErrorMessage(String(err));
        }
      }
    },
    [navigate]
  );

  const resolveAndPlay = useCallback(async () => {
    if (!playState) return;
    const runId = ++runIdRef.current;
    setPhase("resolving");
    setErrorMessage(null);
    setDownloadNotice(null);
    setStreamInfo(null);
    setStreamStatusText(
      passedFilePath
        ? "Opening local media file..."
        : "Searching for best 720p/1080p stream..."
    );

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
      if (runIdRef.current !== runId) return;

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
        await launchNativePlayer(runId, playState, passedFilePath, startTime, nextMeta, null);
        return;
      }

      const resolved =
        playState.type === "movie"
          ? await resolveMovieStream(
              playState.id,
              details?.title,
              details?.release_date
            )
          : await resolveTvStream(
              playState.id,
              playState.season,
              playState.episode,
              details?.title
            );

      if (runIdRef.current !== runId) {
        if (resolved.torrserver_hash) {
          void stopMediaStream(resolved.torrserver_hash);
        }
        return;
      }

      setStreamInfo(resolved);
      await launchNativePlayer(
        runId,
        playState,
        resolved.stream_url,
        startTime,
        nextMeta,
        resolved.torrserver_hash
      );
    } catch (err) {
      if (runIdRef.current === runId) {
        setPhase("error");
        setErrorMessage(String(err));
      }
    }
  }, [playState, getWatched, shouldContinue, passedFilePath, launchNativePlayer]);

  useEffect(() => {
    if (!playState) return;
    void resolveAndPlay();

    return () => {
      runIdRef.current += 1;
      if (playerStartedRef.current) {
        playerStartedRef.current = false;
        void stopExternalPlayer();
      }
      if (activeStreamHashRef.current) {
        void stopMediaStream(activeStreamHashRef.current);
        activeStreamHashRef.current = null;
      }
    };
  }, [playState, resolveAndPlay]);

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
          <>
            <div className="player__status-row">
              <span className="loading-spinner" />
              <span>{streamStatusText}</span>
            </div>
            <div className="player__actions">
              <button
                type="button"
                className="player__action-btn"
                onClick={() => {
                  runIdRef.current += 1;
                  navigate(-1);
                }}
              >
                <FaArrowLeft /> Cancel
              </button>
            </div>
          </>
        )}

        {phase === "playing" && (
          <>
            <p className="player__subtitle">
              {streamInfo && !streamInfo.is_local
                ? `Streaming${streamInfo.quality ? ` ${streamInfo.quality}` : ""}${
                    streamInfo.seeders != null ? ` (${streamInfo.seeders} seeders)` : ""
                  } via RAM buffer — nothing saved to disk.`
                : "Playing fullscreen in mpv."}
            </p>
            <p className="player__subtitle">
              Controls: Left/Right (±10s), Shift+Left/Right (±1m), Space/Enter (Play/Pause),
              Up/Down (Volume), A (Audio), S (Subtitles), O (Progress Bar), Esc/Backspace (Return).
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
                  runIdRef.current += 1;
                  playerStartedRef.current = false;
                  await stopExternalPlayer();
                  if (activeStreamHashRef.current) {
                    await stopMediaStream(activeStreamHashRef.current);
                    activeStreamHashRef.current = null;
                  }
                  navigate(-1);
                }}
              >
                <FaStop /> Stop &amp; Return
              </button>
            </div>
          </>
        )}

        {phase === "error" && (
          <>
            <p className="player__error">
              {errorMessage ?? "Failed to start stream."}
            </p>
            {downloadNotice && (
              <p className="player__notice">{downloadNotice}</p>
            )}
            <div className="player__actions">
              <button
                type="button"
                className="player__action-btn player__action-btn--primary"
                onClick={() => {
                  void resolveAndPlay();
                }}
              >
                <FaPlay /> Retry Stream
              </button>
              <button
                type="button"
                className="player__action-btn"
                onClick={handleRequestDownload}
                disabled={downloadBusy}
              >
                <FaDownload />
                {downloadBusy ? "Requesting..." : "Download Instead"}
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
