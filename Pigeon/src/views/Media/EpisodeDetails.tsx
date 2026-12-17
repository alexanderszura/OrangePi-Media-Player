import { useEffect, useState } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { fetchSeasonInfo, fetchTitleInfo, mediaImagePath } from "../../api";
import { MediaDetails, SeasonDetails } from "../../responses";
import { FaArrowLeft, FaRotateRight } from "react-icons/fa6";
import "../../styles/detail.css";
import { PlayButton } from "../../components/playButton";

export default function EpisodeDetails() {
  const navigate = useNavigate();
  const { id, season, episode } = useParams<{
    id: string;
    season: string;
    episode: string;
  }>();

  const tvId = Number(id);
  const seasonNum = Number(season);
  const episodeNum = Number(episode);

  const [seasonInfo, setSeasonInfo] = useState<SeasonDetails | null>(null);
  const [details, setDetails] = useState<MediaDetails | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [reloadNonce, setReloadNonce] = useState(0);

  useEffect(() => {
    if (
      !id ||
      !season ||
      !episode ||
      Number.isNaN(tvId) ||
      Number.isNaN(seasonNum) ||
      Number.isNaN(episodeNum)
    ) {
      setError("Invalid episode URL.");
      return;
    }

    const controller = new AbortController();
    let cancelled = false;
    setSeasonInfo(null);
    setDetails(null);
    setError(null);

    Promise.all([
      fetchSeasonInfo(tvId, seasonNum, controller.signal),
      fetchTitleInfo("tv", tvId, controller.signal),
    ])
      .then(([sInfo, tInfo]) => {
        if (cancelled) return;
        const ep =
          sInfo.episodes.find((e) => e.episode_number === episodeNum) ??
          sInfo.episodes[episodeNum - 1] ??
          sInfo.episodes[0];
        setSeasonInfo(sInfo);
        setDetails(ep ? { ...tInfo, episode: ep } : tInfo);
      })
      .catch((err) => {
        if (!cancelled && !controller.signal.aborted) {
          setError(`Failed to load episode: ${String(err)}`);
        }
      });

    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [id, season, episode, tvId, seasonNum, episodeNum, reloadNonce]);

  if (error) {
    return (
      <div className="detail-page">
        <div className="detail-state">
          <p>{error}</p>
          <div className="detail-state__actions">
            <button
              type="button"
              className="season-download-button"
              onClick={() => setReloadNonce((n) => n + 1)}
            >
              <FaRotateRight /> Retry
            </button>
            <button
              type="button"
              className="season-download-button"
              onClick={() => navigate(-1)}
            >
              <FaArrowLeft /> Back
            </button>
          </div>
        </div>
      </div>
    );
  }

  if (!seasonInfo || !details) {
    return (
      <div className="detail-page">
        <div className="loading-screen">
          <span className="loading-spinner" />
          <span>Loading episode...</span>
        </div>
      </div>
    );
  }

  const episodeInfo = details.episode;
  if (!episodeInfo) {
    return (
      <div className="detail-page">
        <div className="detail-state">
          <p>Episode not found.</p>
          <button
            type="button"
            className="season-download-button"
            onClick={() => navigate(-1)}
          >
            <FaArrowLeft /> Back
          </button>
        </div>
      </div>
    );
  }

  const metaItems: string[] = [];
  const year = seasonInfo.release_date?.split("-")[0];
  if (year) metaItems.push(year);
  metaItems.push(
    `S${String(seasonInfo.season_number).padStart(2, "0")}E${String(
      episodeInfo.episode_number
    ).padStart(2, "0")}`
  );
  if (episodeInfo.runtime && episodeInfo.runtime > 0) {
    metaItems.push(`${episodeInfo.runtime} min`);
  }
  if (episodeInfo.vote_average > 0) {
    metaItems.push(`${Math.round(episodeInfo.vote_average * 10) / 10}/10`);
  }

  return (
    <div className="detail-page">
      <div className="detail-view">
        <button
          type="button"
          className="back-button icon-button"
          onClick={() => navigate(-1)}
          aria-label="Go back"
        >
          <FaArrowLeft />
        </button>

        <div className="detail-poster">
          <img
            src={mediaImagePath(
              episodeInfo.still_path ?? details.poster_path,
              "w500"
            )}
            alt={episodeInfo.name}
            decoding="async"
            onError={(e) => {
              if (!e.currentTarget.src.endsWith("/noImage.jpg")) {
                e.currentTarget.src = "/noImage.jpg";
              }
            }}
          />
        </div>

        <div className="detail-content">
          <div className="detail-header">
            <h1 className="detail-title">{episodeInfo.name}</h1>
            <div className="detail-meta">
              {metaItems.map((item) => (
                <span key={item}>{item}</span>
              ))}
            </div>
          </div>

          {episodeInfo.overview && (
            <p className="detail-overview">{episodeInfo.overview}</p>
          )}

          <PlayButton type="tv" details={details} showLabel />
        </div>
      </div>
    </div>
  );
}
