import { useLoaderData, useNavigate } from "react-router-dom";
import { fetchSeasonInfo, mediaImagePath } from "../../api";
import { MediaDetails, SeasonDetails } from "../../responses";
import { useCallback, useEffect, useState } from "react";
import { EpisodeCard } from "../../components/episodeCard";
import { FaArrowLeft, FaDownload } from "react-icons/fa6";
import "../../styles/detail.css";
import TVDropdown from "../../components/dropdown";
import { MediaIdentifier, useDataProvider, WatchProgress } from "../../dataContext";
import {
    MediaAvailability,
    getTvSeasonStatus,
    requestTvDownload,
} from "../../mediaStack";

export default function TVDetails() {
    const titleInfo = useLoaderData() as MediaDetails;
    const navigate = useNavigate();
    const { getLatestTV, getSeasonWatched } = useDataProvider();

    const [season, setSeason] = useState<SeasonDetails | null>(null);
    const [seasonError, setSeasonError] = useState<string | null>(null);
    const [seasonNumber, setSeasonNumber] = useState<number>(() => {
        return (
            titleInfo.seasons?.find((s) => s.season_number > 0)?.season_number ??
            titleInfo.seasons?.[0]?.season_number ??
            1
        );
    });
    const [episodeProgressMap, setEpisodeProgressMap] = useState<Map<number, WatchProgress>>(new Map());
    const [episodeAvailabilityMap, setEpisodeAvailabilityMap] = useState<Map<number, MediaAvailability>>(new Map());
    const [latest, setLatest] = useState<MediaIdentifier | null>(null);
    const [seasonDownloadBusy, setSeasonDownloadBusy] = useState(false);
    const [seasonDownloadNotice, setSeasonDownloadNotice] = useState<string | null>(null);

    useEffect(() => {
        let cancelled = false;
        const loadLatest = async () => {
            try {
                const latestTv = await getLatestTV(titleInfo.id);
                if (cancelled) return;
                setLatest(latestTv);
                if (latestTv?.season != null) {
                    setSeasonNumber(latestTv.season);
                }
            } catch {
                // Keep default season
            }
        };

        void loadLatest();
        return () => {
            cancelled = true;
        };
    }, [titleInfo.id, getLatestTV]);

    const refreshSeasonAvailability = useCallback(async () => {
        try {
            const statuses = await getTvSeasonStatus(titleInfo.id, seasonNumber, titleInfo.title);
            setEpisodeAvailabilityMap(
                new Map(statuses.map((item) => [item.episode_number, item.availability]))
            );
        } catch {
            // Keep previous state on transient errors
        }
    }, [titleInfo.id, titleInfo.title, seasonNumber]);

    useEffect(() => {
        let cancelled = false;
        const load = async () => {
            setSeasonError(null);
            try {
                const [seasonData, progress] = await Promise.all([
                    fetchSeasonInfo(titleInfo.id, seasonNumber),
                    getSeasonWatched(titleInfo.id, seasonNumber),
                ]);
                if (cancelled) return;

                setSeason(seasonData);
                setEpisodeProgressMap(new Map(
                    progress
                        .filter((item) => item.episode != null)
                        .map((item) => [item.episode as number, item])
                ));
            } catch (err) {
                if (!cancelled) {
                    setSeasonError(`Failed to load season episodes: ${String(err)}`);
                }
                return;
            }

            if (!cancelled) {
                void refreshSeasonAvailability();
            }
        };

        setSeasonDownloadNotice(null);
        void load();
        return () => {
            cancelled = true;
        };
    }, [titleInfo.id, seasonNumber, getSeasonWatched, refreshSeasonAvailability]);

    // Poll while any episode in this season is actively downloading or monitored
    useEffect(() => {
        const hasPending = Array.from(episodeAvailabilityMap.values()).some(
            (a) => a.state === "downloading" || a.state === "monitored"
        );
        if (!hasPending) return;

        const timer = window.setInterval(() => {
            void refreshSeasonAvailability();
        }, 5000);
        return () => window.clearInterval(timer);
    }, [episodeAvailabilityMap, refreshSeasonAvailability]);

    const handleDownloadSeason = async () => {
        setSeasonDownloadBusy(true);
        setSeasonDownloadNotice(null);
        try {
            const res = await requestTvDownload(titleInfo.id, seasonNumber, null);
            setSeasonDownloadNotice(res.message);
            await refreshSeasonAvailability();
        } catch (err) {
            setSeasonDownloadNotice(String(err));
        } finally {
            setSeasonDownloadBusy(false);
        }
    };

    const seasonCount = titleInfo.seasons?.length ?? 0;
    const image = mediaImagePath(titleInfo.poster_path ?? titleInfo.backdrop_path);

    return (
        <div className="detail-page">
            <div className="detail-view">
            <button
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
                />
            </div>

            <div className="detail-content">
                <div className="detail-header">
                    <h1 className="detail-title">{titleInfo.title}</h1>
                    <div className="detail-meta">
                        <span>{titleInfo.release_date?.split("-")[0]}</span>
                        <span>{titleInfo.genres?.map((g) => g.name).join(", ")}</span>
                        <span>{seasonCount} Season{seasonCount === 1 ? "" : "s"}</span>
                        <span>{Math.round(titleInfo.vote_average * 10) / 10}/10</span>
                    </div>
                </div>

                <p className="detail-overview">{titleInfo.overview}</p>

                {latest && (
                    <button
                        className="continue-button"
                        onClick={() =>
                            navigate(
                                `/play/tv/${titleInfo.id}/${latest.season}/${latest.episode}`,
                                { state: { continue: true } }
                            )
                        }
                    >
                        Continue Watching (S{String(latest.season ?? 1).padStart(2, "0")}E{String(latest.episode ?? 1).padStart(2, "0")})
                    </button>
                )}

                <div className="episodes-header">
                    <h2>Episodes</h2>

                    <div className="episodes-header__controls">
                        <button
                            type="button"
                            className="season-download-button"
                            onClick={handleDownloadSeason}
                            disabled={seasonDownloadBusy}
                        >
                            <FaDownload />
                            {seasonDownloadBusy ? "Requesting..." : "Download Season"}
                        </button>

                        <TVDropdown
                            value={seasonNumber}
                            onChange={setSeasonNumber}
                            options={
                                titleInfo.seasons?.map((s) => ({
                                    label: s.name,
                                    value: s.season_number
                                })) ?? []
                            }
                        />
                    </div>
                </div>

                {seasonDownloadNotice && (
                    <p className="season-download-notice">{seasonDownloadNotice}</p>
                )}

                <h3> {season?.name} </h3>

                <div className="detail-meta">
                    <span>{season?.release_date?.split("-")[0]}</span>
                    <span>{season?.release_date}</span>
                    <span>{Math.round((season?.vote_average ?? 0) * 10) / 10}/10</span>
                </div>

                <p className="detail-overview">{season?.overview}</p>

                <div className="episodes-container">
                    {seasonError ? (
                        <div className="loading-screen">{seasonError}</div>
                    ) : season == null ? (
                        <div className="loading-screen">
                            <span className="loading-spinner" />
                            Loading episodes...
                        </div>
                    ) : (
                        season.episodes.map((e) => (
                            <EpisodeCard
                                key={e.id}
                                episode={e}
                                details={titleInfo}
                                progress={episodeProgressMap.get(e.episode_number)}
                                availability={episodeAvailabilityMap.get(e.episode_number) ?? null}
                                onStatusRefresh={refreshSeasonAvailability}
                            />
                        ))
                    )}
                </div>
            </div>
        </div>
        </div>
    );
}
