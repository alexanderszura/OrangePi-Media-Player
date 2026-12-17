import { useNavigate, useParams } from "react-router-dom";
import { fetchSeasonInfo, fetchTitleInfo, mediaImagePath } from "../../api";
import { MediaDetails, SeasonDetails } from "../../responses";
import { useCallback, useEffect, useMemo, useState } from "react";
import { EpisodeCard } from "../../components/episodeCard";
import { FaArrowLeft, FaDownload, FaRotateRight } from "react-icons/fa6";
import "../../styles/detail.css";
import TVDropdown from "../../components/dropdown";
import { MediaIdentifier, useDataProvider, WatchProgress } from "../../dataContext";
import {
  MediaAvailability,
  getTvSeasonStatus,
  requestTvDownload,
} from "../../mediaStack";

const EPISODES_PAGE_SIZE = 30;

export default function TVDetails() {
  const { id } = useParams<{ id: string }>();
  const tvId = Number(id);
  const navigate = useNavigate();
  const { getLatestTV, getSeasonWatched } = useDataProvider();

  const [titleInfo, setTitleInfo] = useState<MediaDetails | null>(null);
  const [titleError, setTitleError] = useState<string | null>(null);
  const [reloadNonce, setReloadNonce] = useState(0);

  const [seasonNumber, setSeasonNumber] = useState<number | null>(null);
  const [season, setSeason] = useState<SeasonDetails | null>(null);
  const [seasonError, setSeasonError] = useState<string | null>(null);
  const [visibleCount, setVisibleCount] = useState<number>(EPISODES_PAGE_SIZE);

  const [episodeProgressMap, setEpisodeProgressMap] = useState<
    Map<number, WatchProgress>
  >(new Map());
  const [episodeAvailabilityMap, setEpisodeAvailabilityMap] = useState<
    Map<number, MediaAvailability>
  >(new Map());
  const [latest, setLatest] = useState<MediaIdentifier | null>(null);
  const [seasonDownloadBusy, setSeasonDownloadBusy] = useState(false);
  const [seasonDownloadNotice, setSeasonDownloadNotice] = useState<string | null>(
    null
  );

  // 1. Load show metadata + latest watched episode together so we pick the initial season once
  useEffect(() => {
    if (!id || Number.isNaN(tvId)) {
      setTitleError("Invalid TV series ID.");
      return;
    }

    const controller = new AbortController();
    let cancelled = false;

    setTitleInfo(null);
    setTitleError(null);
    setSeasonNumber(null);
    setSeason(null);
    setSeasonError(null);
    setLatest(null);
    setEpisodeProgressMap(new Map());
    setEpisodeAvailabilityMap(new Map());
    setVisibleCount(EPISODES_PAGE_SIZE);

    const loadShow = async () => {
      try {
        const [info, latestTv] = await Promise.all([
          fetchTitleInfo("tv", tvId, controller.signal),
          getLatestTV(tvId).catch(() => null),
        ]);
        if (cancelled) return;

        setTitleInfo(info);
        setLatest(latestTv);

        const availableSeasons = info.seasons ?? [];
        const hasLatestSeason =
          latestTv?.season != null &&
          availableSeasons.some((s) => s.season_number === latestTv.season);

        const initialSeason = hasLatestSeason
          ? (latestTv!.season as number)
          : availableSeasons.find((s) => s.season_number > 0 && s.episode_count > 0)
              ?.season_number ??
            availableSeasons.find((s) => s.season_number > 0)?.season_number ??
            availableSeasons[0]?.season_number ??
            1;

        setSeasonNumber(initialSeason);
      } catch (err) {
        if (!cancelled && !controller.signal.aborted) {
          setTitleError(`Failed to load TV series: ${String(err)}`);
        }
      }
    };

    void loadShow();
    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [id, tvId, getLatestTV, reloadNonce]);

  const showTitle = titleInfo?.title;

  const refreshSeasonAvailability = useCallback(async () => {
    if (Number.isNaN(tvId) || seasonNumber == null) return;
    try {
      const statuses = await getTvSeasonStatus(tvId, seasonNumber, showTitle);
      setEpisodeAvailabilityMap(
        new Map(statuses.map((item) => [item.episode_number, item.availability]))
      );
    } catch {
      // Keep previous availability on transient errors
    }
  }, [tvId, seasonNumber, showTitle]);

  // 2. Load selected season episodes + watch progress
  useEffect(() => {
    if (!titleInfo || seasonNumber == null) return;

    const controller = new AbortController();
    let cancelled = false;

    setSeason(null);
    setSeasonError(null);
    setSeasonDownloadNotice(null);
    setEpisodeProgressMap(new Map());
    setEpisodeAvailabilityMap(new Map());
    setVisibleCount(EPISODES_PAGE_SIZE);

    const loadSeason = async () => {
      try {
        const [seasonData, progress] = await Promise.all([
          fetchSeasonInfo(tvId, seasonNumber, controller.signal),
          getSeasonWatched(tvId, seasonNumber).catch(() => []),
        ]);
        if (cancelled) return;

        setSeason(seasonData);
        setEpisodeProgressMap(
          new Map(
            progress
              .filter((item) => item.episode != null)
              .map((item) => [item.episode as number, item])
          )
        );
      } catch (err) {
        if (!cancelled && !controller.signal.aborted) {
          setSeasonError(`Failed to load season episodes: ${String(err)}`);
        }
        return;
      }

      if (!cancelled) {
        try {
          const statuses = await getTvSeasonStatus(
            tvId,
            seasonNumber,
            titleInfo.title
          );
          if (!cancelled) {
            setEpisodeAvailabilityMap(
              new Map(
                statuses.map((item) => [item.episode_number, item.availability])
              )
            );
          }
        } catch {
          // Optional local/Sonarr status
        }
      }
    };

    void loadSeason();
    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [titleInfo, tvId, seasonNumber, getSeasonWatched]);

  // Poll ONLY while an episode in this season is actively downloading
  const hasActiveDownload = useMemo(
    () =>
      Array.from(episodeAvailabilityMap.values()).some(
        (a) => a.state === "downloading"
      ),
    [episodeAvailabilityMap]
  );

  useEffect(() => {
    if (!hasActiveDownload) return;
    const timer = window.setInterval(() => {
      void refreshSeasonAvailability();
    }, 5000);
    return () => window.clearInterval(timer);
  }, [hasActiveDownload, refreshSeasonAvailability]);

  const handleDownloadSeason = async () => {
    if (seasonNumber == null) return;
    setSeasonDownloadBusy(true);
    setSeasonDownloadNotice(null);
    try {
      const res = await requestTvDownload(tvId, seasonNumber, null);
      setSeasonDownloadNotice(res.message);
      await refreshSeasonAvailability();
    } catch (err) {
      setSeasonDownloadNotice(String(err));
    } finally {
      setSeasonDownloadBusy(false);
    }
  };

  const seasonOptions = useMemo(() => {
    const all = titleInfo?.seasons ?? [];
    const nonEmpty = all.filter((s) => s.episode_count > 0);
    const list = nonEmpty.length > 0 ? nonEmpty : all;
    return list.map((s) => ({
      label: s.name || `Season ${s.season_number}`,
      value: s.season_number,
    }));
  }, [titleInfo?.seasons]);

  if (titleError) {
    return (
      <div className="detail-page">
        <div className="detail-state">
          <p>{titleError}</p>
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
          <span>Loading series...</span>
        </div>
      </div>
    );
  }

  const regularSeasonCount =
    titleInfo.seasons?.filter((s) => s.season_number > 0).length ||
    titleInfo.seasons?.length ||
    0;
  const image = mediaImagePath(
    titleInfo.poster_path ?? titleInfo.backdrop_path,
    "w500"
  );

  const showMeta: string[] = [];
  const showYear = titleInfo.release_date?.split("-")[0];
  if (showYear) showMeta.push(showYear);
  const genreText = titleInfo.genres?.map((g) => g.name).filter(Boolean).join(", ");
  if (genreText) showMeta.push(genreText);
  if (regularSeasonCount > 0) {
    showMeta.push(
      `${regularSeasonCount} Season${regularSeasonCount === 1 ? "" : "s"}`
    );
  }
  if (titleInfo.vote_average > 0) {
    showMeta.push(`${Math.round(titleInfo.vote_average * 10) / 10}/10`);
  }

  const seasonMeta: string[] = [];
  if (season?.release_date) seasonMeta.push(season.release_date);
  if (season && season.episodes.length > 0) {
    seasonMeta.push(
      `${season.episodes.length} Episode${season.episodes.length === 1 ? "" : "s"}`
    );
  }
  if (season && season.vote_average > 0) {
    seasonMeta.push(`${Math.round(season.vote_average * 10) / 10}/10`);
  }

  const totalEpisodes = season?.episodes.length ?? 0;
  const visibleEpisodes = season?.episodes.slice(0, visibleCount) ?? [];
  const remainingEpisodes = Math.max(0, totalEpisodes - visibleEpisodes.length);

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
            src={image}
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
            {showMeta.length > 0 && (
              <div className="detail-meta">
                {showMeta.map((item) => (
                  <span key={item}>{item}</span>
                ))}
              </div>
            )}
          </div>

          {titleInfo.overview && (
            <p className="detail-overview">{titleInfo.overview}</p>
          )}

          {latest && latest.season != null && latest.episode != null && (
            <button
              type="button"
              className="continue-button"
              onClick={() =>
                navigate(`/play/tv/${titleInfo.id}/${latest.season}/${latest.episode}`, {
                  state: { continue: true },
                })
              }
            >
              Continue Watching (S{String(latest.season).padStart(2, "0")}E
              {String(latest.episode).padStart(2, "0")})
            </button>
          )}

          <div className="episodes-header">
            <h2>Episodes</h2>

            <div className="episodes-header__controls">
              <button
                type="button"
                className="season-download-button"
                onClick={handleDownloadSeason}
                disabled={seasonDownloadBusy || seasonNumber == null}
              >
                <FaDownload />
                {seasonDownloadBusy ? "Requesting..." : "Download Season"}
              </button>

              {seasonOptions.length > 0 && seasonNumber != null && (
                <TVDropdown
                  value={seasonNumber}
                  onChange={setSeasonNumber}
                  options={seasonOptions}
                />
              )}
            </div>
          </div>

          {seasonDownloadNotice && (
            <p className="season-download-notice">{seasonDownloadNotice}</p>
          )}

          {season?.name && <h3>{season.name}</h3>}

          {seasonMeta.length > 0 && (
            <div className="detail-meta">
              {seasonMeta.map((item) => (
                <span key={item}>{item}</span>
              ))}
            </div>
          )}

          {season?.overview && (
            <p className="detail-overview">{season.overview}</p>
          )}

          <div className="episodes-container">
            {seasonError ? (
              <div className="loading-screen">{seasonError}</div>
            ) : season == null ? (
              <div className="loading-screen">
                <span className="loading-spinner" />
                <span>Loading episodes...</span>
              </div>
            ) : visibleEpisodes.length === 0 ? (
              <div className="loading-screen">
                No episodes listed for this season yet.
              </div>
            ) : (
              <>
                {visibleEpisodes.map((e) => (
                  <EpisodeCard
                    key={e.id}
                    episode={e}
                    details={titleInfo}
                    progress={episodeProgressMap.get(e.episode_number)}
                    availability={
                      episodeAvailabilityMap.get(e.episode_number) ?? null
                    }
                    onStatusRefresh={refreshSeasonAvailability}
                  />
                ))}
                {remainingEpisodes > 0 && (
                  <button
                    type="button"
                    className="episodes-more-button"
                    onClick={() =>
                      setVisibleCount((prev) => prev + EPISODES_PAGE_SIZE)
                    }
                  >
                    Show More Episodes ({remainingEpisodes} more)
                  </button>
                )}
              </>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
