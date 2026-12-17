import { useCallback, useEffect, useState } from "react";
import { useNavigate } from "react-router-dom";
import {
  FaArrowLeft,
  FaPlay,
  FaRotateRight,
  FaTrash,
  FaXmark,
} from "react-icons/fa6";
import { mediaImagePath } from "../api";
import {
  ActiveDownloadItem,
  DownloadedMediaItem,
  DownloadsOverview,
  cancelActiveDownload,
  deleteDownloadedMedia,
  formatFriendlyEta,
  formatFriendlyStatus,
  getDownloadsOverview,
  playLocalMedia,
} from "../mediaStack";
import "../styles/downloads.css";

function formatBytes(bytes: number | null | undefined): string {
  if (bytes == null || bytes <= 0) return "";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value.toFixed(value >= 100 ? 0 : 1)} ${units[unit]}`;
}

export default function Downloads() {
  const navigate = useNavigate();
  const [overview, setOverview] = useState<DownloadsOverview>({
    active: [],
    downloaded: [],
  });
  const [loading, setLoading] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [confirmDeleteKey, setConfirmDeleteKey] = useState<string | null>(null);
  const [busyKey, setBusyKey] = useState<string | null>(null);

  const loadDownloads = useCallback(async (showSpinner = false) => {
    if (showSpinner) setRefreshing(true);
    try {
      const data = await getDownloadsOverview();
      setOverview(data);
    } catch (err) {
      setNotice(`Failed to load downloads: ${String(err)}`);
    } finally {
      setLoading(false);
      setRefreshing(false);
    }
  }, []);

  useEffect(() => {
    void loadDownloads();
  }, [loadDownloads]);

  // Poll automatically while on the Downloads page (every 2s when active downloads exist)
  useEffect(() => {
    const intervalMs = overview.active.length > 0 ? 2000 : 8000;
    const timer = window.setInterval(() => {
      void loadDownloads(false);
    }, intervalMs);
    return () => window.clearInterval(timer);
  }, [overview.active.length, loadDownloads]);

  const handlePlay = async (item: DownloadedMediaItem) => {
    if (!item.file_path) {
      setNotice("Video file path could not be resolved on disk.");
      return;
    }

    if (item.tmdb_id != null) {
      if (
        item.media_type === "tv" &&
        item.season_number != null &&
        item.episode_number != null
      ) {
        navigate(
          `/play/TV/${item.tmdb_id}/${item.season_number}/${item.episode_number}`,
          { state: { continue: true, filePath: item.file_path } }
        );
        return;
      }

      if (item.media_type === "movie") {
        navigate(`/play/Movie/${item.tmdb_id}`, {
          state: { continue: true, filePath: item.file_path },
        });
        return;
      }
    }

    // Local-only file without a TMDB ID: play directly via native system player
    setBusyKey(item.key);
    setNotice(null);
    try {
      await playLocalMedia({
        mediaId: 0,
        mediaType: item.media_type === "tv" ? "tv" : "movie",
        filePath: item.file_path,
        title: item.title,
      });
    } catch (err) {
      setNotice(String(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleDelete = async (item: DownloadedMediaItem) => {
    setBusyKey(item.key);
    setNotice(null);
    try {
      const msg = await deleteDownloadedMedia({
        source: item.source,
        arrItemId: item.arr_item_id,
        arrFileId: item.arr_file_id,
        filePath: item.file_path,
      });
      setConfirmDeleteKey(null);
      setNotice(`${item.title}: ${msg}`);
      await loadDownloads(false);
    } catch (err) {
      setNotice(`Delete failed: ${String(err)}`);
    } finally {
      setBusyKey(null);
    }
  };

  const handleCancelActive = async (item: ActiveDownloadItem) => {
    const key = `queue-${item.source}-${item.queue_id}`;
    setBusyKey(key);
    setNotice(null);
    try {
      const msg = await cancelActiveDownload(item.source, item.queue_id);
      setNotice(`${item.title}: ${msg}`);
      await loadDownloads(false);
    } catch (err) {
      setNotice(`Cancel failed: ${String(err)}`);
    } finally {
      setBusyKey(null);
    }
  };

  return (
    <div className="downloads-page">
      <div className="downloads-view">
        <div className="downloads-header">
          <div className="downloads-header__left">
            <button
              type="button"
              className="icon-button"
              onClick={() => navigate(-1)}
              aria-label="Go back"
            >
              <FaArrowLeft />
            </button>
            <div>
              <h1>Downloads</h1>
              <p className="downloads-subtitle">
                Monitor active downloads and manage media saved on disk.
              </p>
            </div>
          </div>

          <button
            type="button"
            className="downloads-btn"
            onClick={() => void loadDownloads(true)}
            disabled={refreshing}
          >
            <FaRotateRight />
            {refreshing ? "Refreshing..." : "Refresh"}
          </button>
        </div>

        {notice && <div className="downloads-banner">{notice}</div>}

        {loading ? (
          <div className="loading-screen">
            <span className="loading-spinner" />
            Loading downloads...
          </div>
        ) : (
          <>
            <section className="downloads-section">
              <div className="downloads-section__header">
                <h2>Currently Downloading</h2>
                <span className="badge badge--accent">
                  {overview.active.length} active
                </span>
              </div>

              {overview.active.length === 0 ? (
                <p className="downloads-empty">
                  No active downloads right now.
                </p>
              ) : (
                <div className="downloads-list">
                  {overview.active.map((item) => {
                    const rowKey = `queue-${item.source}-${item.queue_id}`;
                    const downloadedBytes = Math.max(
                      0,
                      item.size_bytes - item.size_left_bytes
                    );
                    return (
                      <div className="download-row" key={rowKey}>
                        <div className="download-row__info">
                          <div className="download-row__title-line">
                            <span className="badge">
                              {item.media_type === "tv" ? "TV" : "Movie"}
                            </span>
                            <span className="download-row__title">
                              {item.title}
                            </span>
                          </div>

                          <div className="download-row__meta">
                            {item.subtitle && <span>{item.subtitle}</span>}
                            <span>{item.progress.toFixed(1)}%</span>
                            {item.download_speed_bps != null && item.download_speed_bps > 0 && (
                              <span>{formatBytes(item.download_speed_bps)}/s</span>
                            )}
                            {item.size_bytes > 0 && (
                              <span>
                                {formatBytes(downloadedBytes)} /{" "}
                                {formatBytes(item.size_bytes)}
                              </span>
                            )}
                            <span>{formatFriendlyStatus(item.status)}</span>
                            {item.time_left && (
                              <span>{formatFriendlyEta(item.time_left)} left</span>
                            )}
                          </div>

                          <div className="download-row__progress-bar">
                            <div
                              className="download-row__progress-fill"
                              style={{ width: `${item.progress}%` }}
                            />
                          </div>
                        </div>

                        <div className="download-row__actions">
                          <button
                            type="button"
                            className="downloads-btn downloads-btn--danger"
                            disabled={busyKey === rowKey}
                            onClick={() => void handleCancelActive(item)}
                          >
                            <FaXmark />
                            {busyKey === rowKey ? "Canceling..." : "Cancel"}
                          </button>
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </section>

            <section className="downloads-section">
              <div className="downloads-section__header">
                <h2>Downloaded Media</h2>
                <span className="badge">
                  {overview.downloaded.length} item
                  {overview.downloaded.length === 1 ? "" : "s"}
                </span>
              </div>

              {overview.downloaded.length === 0 ? (
                <p className="downloads-empty">
                  Nothing downloaded yet. Search for a movie or show and click
                  Download to get started.
                </p>
              ) : (
                <div className="downloads-list">
                  {overview.downloaded.map((item) => {
                    const isConfirming = confirmDeleteKey === item.key;
                    const isBusy = busyKey === item.key;

                    return (
                      <div className="download-row" key={item.key}>
                        <div className="download-row__poster">
                          <img
                            src={mediaImagePath(item.poster_path, "w300")}
                            alt={item.title}
                            loading="lazy"
                            decoding="async"
                            onError={(e) => {
                              if (!e.currentTarget.src.endsWith("/noImage.jpg")) {
                                e.currentTarget.src = "/noImage.jpg";
                              }
                            }}
                          />
                        </div>

                        <div className="download-row__info">
                          <div className="download-row__title-line">
                            <span className="badge">
                              {item.media_type === "tv" ? "TV" : "Movie"}
                            </span>
                            <span className="download-row__title">
                              {item.title}
                            </span>
                          </div>

                          <div className="download-row__meta">
                            {item.subtitle && <span>{item.subtitle}</span>}
                            {item.size_bytes != null && item.size_bytes > 0 && (
                              <span>{formatBytes(item.size_bytes)}</span>
                            )}
                          </div>
                        </div>

                        <div className="download-row__actions">
                          {item.file_path && !isConfirming && (
                            <button
                              type="button"
                              className="downloads-btn downloads-btn--play"
                              disabled={isBusy}
                              onClick={() => void handlePlay(item)}
                            >
                              <FaPlay /> Play
                            </button>
                          )}

                          {isConfirming ? (
                            <>
                              <button
                                type="button"
                                className="downloads-btn downloads-btn--danger"
                                disabled={isBusy}
                                onClick={() => void handleDelete(item)}
                              >
                                <FaTrash />
                                {isBusy ? "Deleting..." : "Confirm Delete"}
                              </button>
                              <button
                                type="button"
                                className="downloads-btn"
                                disabled={isBusy}
                                onClick={() => setConfirmDeleteKey(null)}
                              >
                                Cancel
                              </button>
                            </>
                          ) : (
                            <button
                              type="button"
                              className="downloads-btn downloads-btn--danger"
                              disabled={isBusy}
                              onClick={() => setConfirmDeleteKey(item.key)}
                            >
                              <FaTrash /> Delete
                            </button>
                          )}
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </section>
          </>
        )}
      </div>
    </div>
  );
}
