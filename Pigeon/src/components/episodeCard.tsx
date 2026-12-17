import { useMemo } from "react";
import { mediaImagePath } from "../api";
import { MediaDetails, SeasonEpisode } from "../responses";
import "./episodeCard.css";
import { useNavigate } from "react-router-dom";
import { PlayButton } from "./playButton";
import { WatchProgress } from "../dataContext";
import { MediaAvailability } from "../mediaStack";

interface EpisodeCardProps {
    details: MediaDetails
    episode: SeasonEpisode
    progress?: WatchProgress
    availability?: MediaAvailability | null
    onStatusRefresh?: () => void
}

export function EpisodeCard({ episode, details, progress, availability, onStatusRefresh }: EpisodeCardProps) {
  const imageUrl = mediaImagePath(episode.still_path, "w300");

  const navigate = useNavigate();
  const percentageWatched =
    progress == null || progress.total_time <= 0
      ? 0
      : Math.min(100, Math.max(0, (progress.time_watched / progress.total_time) * 100));

  const fullDetails: MediaDetails = useMemo(
    () => ({
      ...details,
      episode: episode,
    }),
    [details, episode]
  );

  return (
    <div
        className="episode-card"
        title={episode.overview}
        onClick={() =>
            navigate(
                `/title/TV/${details.id}/${episode.season_number}/${episode.episode_number}`
            )
        }
    >
        <span className="episode-number">{episode.episode_number}</span>

        <div className="episode-thumb">
            <img
                src={imageUrl}
                alt={episode.name}
                loading="lazy"
                decoding="async"
                onError={(e) => {
                    if (!e.currentTarget.src.endsWith("/noImage.jpg")) {
                        e.currentTarget.src = "/noImage.jpg";
                    }
                }}
            />
            {progress && (
                <div className="episode-progress" role="progressbar" aria-valuenow={Math.round(percentageWatched)} aria-valuemin={0} aria-valuemax={100} aria-label={`Watch progress: ${Math.round(percentageWatched)}%`}>
                    <div className="episode-progress-fill" style={{ width: `${percentageWatched}%` }} />
                </div>
            )}
        </div>

        <div className="episode-info">
            <h3 className="episode-name">{episode.name}</h3>

            <div className="episode-meta-row">
                {episode.runtime ? (
                    <span className="episode-runtime">{episode.runtime} min</span>
                ) : null}
                {availability?.state === "available" && (
                    <span className="badge badge--accent">Downloaded</span>
                )}
                {availability?.state === "downloading" && (
                    <span className="badge">
                        {(availability.progress ?? 0) >= 99.5
                            ? "Finishing up..."
                            : `Downloading${availability.progress != null && availability.progress > 0 ? ` ${Math.round(availability.progress)}%` : "..."}`}
                    </span>
                )}
            </div>

            {episode.overview && (
                <p className="episode-overview">
                    {episode.overview}
                </p>
            )}
        </div>

        <div onClick={(e) => e.stopPropagation()}>
            <PlayButton
                type="tv"
                details={fullDetails}
                watchProgress={progress ?? null}
                availability={availability}
                onStatusRefresh={onStatusRefresh}
            />
        </div>
    </div>
  );
}
