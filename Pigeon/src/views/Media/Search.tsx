import { useEffect, useRef, useState } from "react";
import { useNavigate } from "react-router-dom";
import "../../styles/search.css";
import { FaArrowLeftLong, FaArrowRightLong, FaDownload, FaGear } from "react-icons/fa6";
import * as API from "../../api";
import { SearchResult } from "../../responses";
import Keyboard from "../../components/keyboardCard.tsx";
import { MediaCard } from "../../components/mediaCard.tsx";
import { getCurrentVersion } from "../../updater.ts";
import { MediaIdentifier, useDataProvider, WatchProgress } from "../../dataContext.tsx";
import { getDownloadedLibrary, getDownloadsOverview } from "../../mediaStack.ts";

export default function Search() {
    const navigate = useNavigate();
    const [search, setSearch] = useState("");
    const [media, setMedia] = useState<SearchResult[]>([]);
    const [homeHeading, setHomeHeading] = useState("Continue Watching");
    const [activeDownloadCount, setActiveDownloadCount] = useState(0);
    const [page, setPage] = useState(0);
    const [version, setVersion] = useState("");
    const [watchProgressMap, setWatchProgressMap] = useState<Map<string, WatchProgress>>(new Map());
    const searchSeqRef = useRef(0);
    const searchAbortRef = useRef<AbortController | null>(null);
    const { getMultiWatched, getLatestWatched } = useDataProvider();

    useEffect(() => {
        getCurrentVersion().then(setVersion);
        getDownloadsOverview()
            .then((overview) => setActiveDownloadCount(overview.active.length))
            .catch(() => {});
    }, []);

    const MAX_TITLES_PER_PAGE = 15;

    const maxPages = Math.ceil(media.length / MAX_TITLES_PER_PAGE);
    const getProgressKey = (item: Pick<SearchResult, "id" | "media_type">) => `${item.media_type}-${item.id}`;

    useEffect(() => {
        void updateSearch("");
        return () => {
            searchAbortRef.current?.abort();
        };
    }, []);

    async function updateSearch(value: string) {
        const seq = ++searchSeqRef.current;
        searchAbortRef.current?.abort();
        const controller = new AbortController();
        searchAbortRef.current = controller;

        setSearch(value);
        setPage(0);

        if (value === "") {
            const [recentProgress, downloadedLibrary] = await Promise.all([
                getLatestWatched(MAX_TITLES_PER_PAGE * 4).catch(() => []),
                getDownloadedLibrary().catch(() => []),
            ]);
            if (searchSeqRef.current !== seq) return;

            const seenKeys = new Set<string>();
            const combined: SearchResult[] = [];
            const progressEntries: [string, WatchProgress][] = [];

            for (const item of recentProgress) {
                if (item.media_type !== "movie" && item.media_type !== "tv") continue;
                const key = `${item.media_type}-${item.media_id}`;
                if (seenKeys.has(key)) continue;
                seenKeys.add(key);
                progressEntries.push([key, item]);
                combined.push({
                    id: item.media_id,
                    media_type: item.media_type as "movie" | "tv",
                    title: item.title ?? "Unknown Title",
                    release_date: item.release_date ?? "",
                    poster_path: item.poster_path ?? item.backdrop_path,
                    backdrop_path: item.backdrop_path,
                    genre_ids: [],
                });
            }

            const recentCount = combined.length;

            for (const item of downloadedLibrary) {
                const key = `${item.media_type}-${item.id}`;
                if (seenKeys.has(key)) continue;
                seenKeys.add(key);
                combined.push({
                    id: item.id,
                    media_type: item.media_type,
                    title: item.title,
                    release_date: item.release_date ?? "",
                    poster_path: item.poster_path ?? item.backdrop_path,
                    backdrop_path: item.backdrop_path,
                    overview: item.overview ?? undefined,
                    vote_average: item.vote_average ?? undefined,
                    genre_ids: [],
                });
            }

            if (recentCount > 0 && downloadedLibrary.length > 0) {
                setHomeHeading("Continue Watching & Downloaded");
            } else if (recentCount === 0 && downloadedLibrary.length > 0) {
                setHomeHeading("Downloaded Library");
            } else {
                setHomeHeading("Continue Watching");
            }

            setWatchProgressMap(new Map(progressEntries));
            setMedia(combined);
            return;
        }

        try {
            const searchedMedia = await API.fetchSearchedMedia(value, controller.signal);
            if (searchSeqRef.current !== seq) return;

            const progress = await getMultiWatched(
                searchedMedia
                    .filter(item => item.media_type === "movie")
                    .map<MediaIdentifier>(item => ({
                        id: item.id,
                        season: null,
                        episode: null
                    }))
            ).catch(() => []);
            if (searchSeqRef.current !== seq) return;

            setWatchProgressMap(new Map(progress.map(item => [`${item.media_type}-${item.media_id}`, item])));
            setMedia(searchedMedia);
        } catch {
            // Aborted or transient network failure; keep last valid results
        }
    }

    function rightPage() {
        if (maxPages <= 1) return;
        setPage((page + 1) % maxPages);
    }

    function leftPage() {
        if (maxPages <= 1) return;
        setPage((page - 1 + maxPages) % maxPages);
    }

    return (
        <div className="search-view">
            <div className="search-panel">
                <div className="search-panel-header">
                    <h1 className="search-heading">Search TV & Movies</h1>
                    <div className="search-panel-actions">
                        <button
                            type="button"
                            className="icon-button search-downloads-btn"
                            aria-label="Downloads"
                            title="Downloads"
                            onClick={() => navigate("/downloads")}
                        >
                            <FaDownload />
                            {activeDownloadCount > 0 && (
                                <span className="search-downloads-badge">
                                    {activeDownloadCount}
                                </span>
                            )}
                        </button>
                        <button
                            type="button"
                            className="icon-button"
                            aria-label="Media stack and player settings"
                            title="Settings"
                            onClick={() => navigate("/settings")}
                        >
                            <FaGear />
                        </button>
                    </div>
                </div>
                <input
                    id="search"
                    className="search-input"
                    type="text"
                    data-autofocus
                    value={search}
                    autoComplete="off"
                    placeholder="Search TV & Movies"
                    onChange={async (e) => updateSearch(e.target.value)}
                />
                <Keyboard
                    keyCallback={(key) => updateSearch(search + key)}
                    delCallback={() => {
                        if (search.length > 0)
                            updateSearch(search.substring(0, search.length - 1))
                    }}
                    clearCallback={() => updateSearch("")}
                />

                <div className='version'>
                    V{version}
                </div>
            </div>

            <div className="search-results">
                {media.length === 0 ? (
                    <div className="search-empty">
                        Start typing to find something to watch
                    </div>
                ) : (
                    <>
                        <div className="continue-text">
                            {search === "" ? homeHeading : "Search Results"}
                        </div>
                        <div className="media-container">
                            {media
                                .slice(
                                    page * MAX_TITLES_PER_PAGE,
                                    (page + 1) * MAX_TITLES_PER_PAGE
                                )
                                .map((item) => (
                                    <MediaCard
                                        key={`${item.media_type}-${item.id}`}
                                        media={item}
                                        progress={watchProgressMap.get(getProgressKey(item))}
                                    />
                                ))}
                        </div>

                        <div className="page-button">
                            <button onClick={leftPage} disabled={page == 0}>
                                <FaArrowLeftLong />
                            </button>
                            <button onClick={rightPage} disabled={page == maxPages - 1}>
                                <FaArrowRightLong />
                            </button>
                        </div>
                    </>
                )}
            </div>
        </div>
    );
}
