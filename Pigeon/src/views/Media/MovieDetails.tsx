import { useEffect, useState } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { fetchTitleInfo, mediaImagePath } from "../../api";
import { MediaDetails } from "../../responses";
import { FaArrowLeft, FaRotateRight } from "react-icons/fa6";
import "../../styles/detail.css";
import { PlayButton } from "../../components/playButton";

export default function MovieDetails() {
  const navigate = useNavigate();
  const { id } = useParams<{ id: string }>();
  const movieId = Number(id);

  const [titleInfo, setTitleInfo] = useState<MediaDetails | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [reloadNonce, setReloadNonce] = useState(0);

  useEffect(() => {
    if (!id || Number.isNaN(movieId)) {
      setError("Invalid movie ID.");
      return;
    }

    const controller = new AbortController();
    let cancelled = false;
    setTitleInfo(null);
    setError(null);

    fetchTitleInfo("movie", movieId, controller.signal)
      .then((info) => {
        if (!cancelled) setTitleInfo(info);
      })
      .catch((err) => {
        if (!cancelled && !controller.signal.aborted) {
          setError(`Failed to load movie: ${String(err)}`);
        }
      });

    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [id, movieId, reloadNonce]);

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

  if (!titleInfo) {
    return (
      <div className="detail-page">
        <div className="loading-screen">
          <span className="loading-spinner" />
          <span>Loading movie...</span>
        </div>
      </div>
    );
  }

  const metaItems: string[] = [];
  const year = titleInfo.release_date?.split("-")[0];
  if (year) metaItems.push(year);
  const genres = titleInfo.genres?.map((g) => g.name).filter(Boolean).join(", ");
  if (genres) metaItems.push(genres);
  if (titleInfo.runtime && titleInfo.runtime > 0) {
    metaItems.push(`${titleInfo.runtime} min`);
  }
  if (titleInfo.vote_average > 0) {
    metaItems.push(`${Math.round(titleInfo.vote_average * 10) / 10}/10`);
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
            src={mediaImagePath(titleInfo.poster_path, "w500")}
            alt={titleInfo.title}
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
            <h1 className="detail-title">{titleInfo.title}</h1>
            {metaItems.length > 0 && (
              <div className="detail-meta">
                {metaItems.map((item) => (
                  <span key={item}>{item}</span>
                ))}
              </div>
            )}
          </div>

          {titleInfo.overview && (
            <p className="detail-overview">{titleInfo.overview}</p>
          )}

          <PlayButton type="movie" details={titleInfo} showLabel />
        </div>
      </div>
    </div>
  );
}
