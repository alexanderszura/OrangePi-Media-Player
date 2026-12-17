import { useCallback, useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { MediaDetails } from "../responses";
import { FaCirclePlay, FaDownload, FaSpinner } from "react-icons/fa6";
import "./playButton.css";
import { useNavigate } from "react-router-dom";
import { useDataProvider, WatchProgress } from "../dataContext";
import {
  MediaAvailability,
  getEpisodeMediaStatus,
  getMovieMediaStatus,
  requestMovieDownload,
  requestTvDownload,
} from "../mediaStack";

interface PlayButtonProps {
  type: "tv" | "movie";
  details: MediaDetails;
  availability?: MediaAvailability | null;
  onStatusRefresh?: () => void;
  showLabel?: boolean;
}

export function PlayButton({
  type,
  details,
  availability: externalAvailability,
  onStatusRefresh,
  showLabel = false,
}: PlayButtonProps) {
  const navigate = useNavigate();
  const [isChoiceOpen, setIsChoiceOpen] = useState(false);
  const [watchProgress, setWatchProgress] = useState<WatchProgress | null>(null);
  const [internalAvailability, setInternalAvailability] =
    useState<MediaAvailability | null>(null);
  const [requesting, setRequesting] = useState(false);
  const [feedback, setFeedback] = useState<string | null>(null);

  const { getWatched } = useDataProvider();
  const episodeData = details?.episode;

  const availability =
    externalAvailability !== undefined ? externalAvailability : internalAvailability;

  const refreshLocalAvailability = useCallback(async () => {
    if (externalAvailability !== undefined) {
      onStatusRefresh?.();
      return;
    }

    try {
      const status =
        type === "movie"
          ? await getMovieMediaStatus(details.id, details.title, details.release_date)
          : episodeData
            ? await getEpisodeMediaStatus(
                details.id,
                episodeData.season_number,
                episodeData.episode_number,
                details.title
              )
            : null;
      setInternalAvailability(status);
    } catch {
      // Leave previous availability
    }
  }, [
    externalAvailability,
    onStatusRefresh,
    type,
    details.id,
    details.title,
    details.release_date,
    episodeData,
  ]);

  useEffect(() => {
    const load = async () => {
      setWatchProgress(
        await getWatched({
          id: details.id,
          season: episodeData?.season_number ?? null,
          episode: episodeData?.episode_number ?? null,
        })
      );
      if (externalAvailability === undefined) {
        await refreshLocalAvailability();
      }
    };

    void load();
  }, [details, episodeData, externalAvailability, getWatched, refreshLocalAvailability]);

  // Poll when downloading/monitored if this button owns its own status
  useEffect(() => {
    if (
      externalAvailability !== undefined ||
      (availability?.state !== "downloading" && availability?.state !== "monitored")
    ) {
      return;
    }

    const timer = window.setInterval(() => {
      void refreshLocalAvailability();
    }, 4500);
    return () => window.clearInterval(timer);
  }, [externalAvailability, availability?.state, refreshLocalAvailability]);

  const mediaName = type === "tv" ? episodeData?.name : details.title;

  const playNavigation = (_continue: boolean) => {
    const navState = {
      continue: _continue,
      filePath: availability?.file_path ?? undefined,
    };

    if (type === "tv") {
      navigate(
        `/play/TV/${details.id}/${episodeData?.season_number}/${episodeData?.episode_number}`,
        { state: navState }
      );
    } else {
      navigate(`/play/Movie/${details.id}`, { state: navState });
    }
  };

  const handleDownload = async () => {
    setRequesting(true);
    setFeedback(null);
    try {
      const res =
        type === "movie"
          ? await requestMovieDownload(details.id)
          : await requestTvDownload(
              details.id,
              episodeData?.season_number ?? 1,
              episodeData?.episode_number ?? null
            );
      setFeedback(res.message);
      if (externalAvailability === undefined) {
        setInternalAvailability({
          state: "monitored",
          file_path: null,
          progress: null,
          status_text: "Searching / waiting for release",
          size_bytes: null,
          arr_id: null,
        });
      } else {
        onStatusRefresh?.();
      }
    } catch (err) {
      setFeedback(String(err));
    } finally {
      setRequesting(false);
    }
  };

  const playChoicePopup = isChoiceOpen
    ? createPortal(
        <div
          className="play-choice"
          onClick={() => setIsChoiceOpen(false)}
          role="presentation"
        >
          <section
            aria-label="Play options"
            aria-modal="true"
            className="play-choice__dialog"
            onClick={(event) => event.stopPropagation()}
            role="dialog"
          >
            <div className="play-choice__actions">
              <button
                className="play-choice__button play-choice__button--secondary"
                type="button"
                onClick={() => {
                  playNavigation(false);
                  setIsChoiceOpen(false);
                }}
              >
                Restart
              </button>
              <button
                className="play-choice__button play-choice__button--primary"
                type="button"
                onClick={() => {
                  playNavigation(true);
                  setIsChoiceOpen(false);
                }}
              >
                Continue
              </button>
            </div>
          </section>
        </div>,
        document.body
      )
    : null;

  const isAvailable = availability?.state === "available" && Boolean(availability.file_path);
  const isDownloading = availability?.state === "downloading";
  const isMonitored = availability?.state === "monitored";

  const handlePrimaryClick = () => {
    if (isAvailable) {
      if (watchProgress) {
        setIsChoiceOpen(true);
      } else {
        playNavigation(false);
      }
    } else if (!isDownloading && !requesting) {
      void handleDownload();
    }
  };

  const renderIcon = () => {
    if (isAvailable) return <FaCirclePlay />;
    if (requesting || isDownloading) {
      return <FaSpinner className="play-button-spin" />;
    }
    return <FaDownload />;
  };

  const labelText = isAvailable
    ? watchProgress
      ? "Play / Resume"
      : "Play"
    : requesting
      ? "Requesting..."
      : isDownloading
        ? `Downloading${availability?.progress != null ? ` ${Math.round(availability.progress)}%` : "..."}`
        : isMonitored
          ? "Monitored (Retry Search)"
          : "Download";

  return (
    <div className={showLabel ? "play-button-group" : undefined}>
      <button
        type="button"
        className={
          showLabel
            ? `play-button-labeled ${isAvailable ? "play-button-labeled--ready" : ""}`
            : `play-button-icon ${isAvailable ? "play-button-icon--ready" : "play-button-icon--download"}`
        }
        aria-label={`${labelText} ${mediaName ?? ""}`.trim()}
        title={availability?.status_text ?? labelText}
        disabled={requesting || isDownloading}
        onClick={handlePrimaryClick}
      >
        {renderIcon()}
        {showLabel && <span>{labelText}</span>}
      </button>

      {showLabel && (feedback || (!isAvailable && availability?.status_text)) && (
        <p className="play-button-feedback">
          {feedback ?? availability?.status_text}
        </p>
      )}

      {playChoicePopup}
    </div>
  );
}
