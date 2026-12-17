import { useEffect, useState } from "react";
import { useNavigate } from "react-router-dom";
import { FaArrowLeft, FaCheck, FaKey, FaStethoscope } from "react-icons/fa6";
import TVDropdown from "../components/dropdown";
import {
  AppConfig,
  StackStatus,
  discoverLocalArrKeys,
  getAppConfig,
  saveAppConfig,
  testMediaStack,
} from "../mediaStack";
import "../styles/settings.css";

const PLAYER_OPTIONS = [
  { label: "Auto (mpv -> vlc -> ffplay)", value: "auto" },
  { label: "mpv (recommended, resume sync)", value: "mpv" },
  { label: "VLC", value: "vlc" },
  { label: "ffplay", value: "ffplay" },
];

export default function Settings() {
  const navigate = useNavigate();
  const [config, setConfig] = useState<AppConfig | null>(null);
  const [status, setStatus] = useState<StackStatus | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [testing, setTesting] = useState(false);

  useEffect(() => {
    const load = async () => {
      try {
        const loaded = await getAppConfig();
        setConfig(loaded);
        const health = await testMediaStack();
        setStatus(health);
      } catch (err) {
        setMessage(`Failed to load settings: ${String(err)}`);
      }
    };
    void load();
  }, []);

  if (!config) {
    return (
      <div className="loading-screen">
        <span className="loading-spinner" />
        Loading settings...
      </div>
    );
  }

  const updateField = <K extends keyof AppConfig>(key: K, value: AppConfig[K]) => {
    setConfig((prev) => (prev ? { ...prev, [key]: value } : prev));
  };

  const handleSave = async () => {
    setSaving(true);
    setMessage(null);
    try {
      const saved = await saveAppConfig(config);
      setConfig(saved);
      const health = await testMediaStack();
      setStatus(health);
      setMessage("Settings saved.");
    } catch (err) {
      setMessage(`Failed to save settings: ${String(err)}`);
    } finally {
      setSaving(false);
    }
  };

  const handleTest = async () => {
    setTesting(true);
    setMessage(null);
    try {
      await saveAppConfig(config);
      const health = await testMediaStack();
      setStatus(health);
      setMessage("Connection check complete.");
    } catch (err) {
      setMessage(`Test failed: ${String(err)}`);
    } finally {
      setTesting(false);
    }
  };

  const handleDiscoverKeys = async () => {
    setMessage(null);
    try {
      await saveAppConfig(config);
      const discovered = await discoverLocalArrKeys();
      const next: AppConfig = {
        ...config,
        radarr_api_key: discovered.radarr_api_key ?? config.radarr_api_key,
        sonarr_api_key: discovered.sonarr_api_key ?? config.sonarr_api_key,
      };
      setConfig(next);
      const found: string[] = [];
      if (discovered.radarr_api_key) found.push("Radarr");
      if (discovered.sonarr_api_key) found.push("Sonarr");
      if (found.length > 0) {
        const saved = await saveAppConfig(next);
        setConfig(saved);
        setStatus(await testMediaStack());
        setMessage(`Auto-detected API key(s) for: ${found.join(", ")}.`);
      } else {
        setMessage(
          "No local config.xml files found near the media folder. Paste your Radarr/Sonarr API keys from Settings -> General."
        );
      }
    } catch (err) {
      setMessage(`Auto-detect failed: ${String(err)}`);
    }
  };

  return (
    <div className="settings-page">
      <div className="settings-view">
        <div className="settings-header">
        <button
          type="button"
          className="icon-button"
          onClick={() => navigate(-1)}
          aria-label="Go back"
        >
          <FaArrowLeft />
        </button>
        <div>
          <h1>Media Stack &amp; Player Settings</h1>
          <p className="settings-subtitle">
            Configure TorrServer direct streaming, Radarr/Sonarr release search, local folders, and the native OS video player.
          </p>
        </div>
      </div>

      {message && <div className="settings-banner">{message}</div>}

      <section className="settings-card">
        <h2>Storage &amp; Native Player</h2>
        <div className="settings-grid">
          <div className="settings-field settings-field--full">
            <label htmlFor="media-dir">Media Folder (contains movies/ and tv/)</label>
            <input
              id="media-dir"
              type="text"
              value={config.media_dir}
              onChange={(e) => updateField("media_dir", e.target.value)}
              placeholder="/home/aszura/Documents/projects/seerr/downloads/media"
            />
            <span className="settings-hint">
              Docker paths like /data/media/... are automatically mapped to this host folder.
            </span>
          </div>

          <div className="settings-field">
            <label>System Video Player</label>
            <TVDropdown
              className="settings-dropdown"
              value={config.player_command}
              onChange={(val) => updateField("player_command", val)}
              options={PLAYER_OPTIONS}
            />
          </div>

          <div className="settings-field">
            <label htmlFor="player-args">Extra Player Arguments (optional)</label>
            <input
              id="player-args"
              type="text"
              value={config.player_extra_args}
              onChange={(e) => updateField("player_extra_args", e.target.value)}
              placeholder="--hwdec=auto-safe"
            />
            <span className="settings-hint">
              Runs natively outside the webview for Orange Pi hardware decoding.
            </span>
          </div>
        </div>
      </section>

      <section className="settings-card">
        <h2>Radarr (Movies) &amp; Sonarr (TV)</h2>
        <div className="settings-grid">
          <div className="settings-field">
            <label htmlFor="radarr-url">Radarr URL</label>
            <input
              id="radarr-url"
              type="text"
              value={config.radarr_url}
              onChange={(e) => updateField("radarr_url", e.target.value)}
              placeholder="http://localhost:7878"
            />
          </div>

          <div className="settings-field">
            <label htmlFor="radarr-key">Radarr API Key</label>
            <input
              id="radarr-key"
              type="password"
              value={config.radarr_api_key}
              onChange={(e) => updateField("radarr_api_key", e.target.value)}
              placeholder="From Radarr -> Settings -> General"
            />
          </div>

          <div className="settings-field">
            <label htmlFor="sonarr-url">Sonarr URL</label>
            <input
              id="sonarr-url"
              type="text"
              value={config.sonarr_url}
              onChange={(e) => updateField("sonarr_url", e.target.value)}
              placeholder="http://localhost:8989"
            />
          </div>

          <div className="settings-field">
            <label htmlFor="sonarr-key">Sonarr API Key</label>
            <input
              id="sonarr-key"
              type="password"
              value={config.sonarr_api_key}
              onChange={(e) => updateField("sonarr_api_key", e.target.value)}
              placeholder="From Sonarr -> Settings -> General"
            />
          </div>

          <div className="settings-field settings-field--full">
            <label htmlFor="torrserver-url">TorrServer URL (Direct RAM Streaming)</label>
            <input
              id="torrserver-url"
              type="text"
              value={config.torrserver_url}
              onChange={(e) => updateField("torrserver_url", e.target.value)}
              placeholder="http://localhost:8090"
            />
            <span className="settings-hint">
              Streams movies &amp; episodes straight to mpv from RAM without saving large files to disk.
            </span>
          </div>

          <div className="settings-field settings-field--full">
            <label htmlFor="qbit-url">qBittorrent URL (optional offline downloads)</label>
            <input
              id="qbit-url"
              type="text"
              value={config.qbittorrent_url}
              onChange={(e) => updateField("qbittorrent_url", e.target.value)}
              placeholder="http://localhost:8080"
            />
          </div>

          <div className="settings-field">
            <label htmlFor="qbit-user">qBittorrent Username</label>
            <input
              id="qbit-user"
              type="text"
              value={config.qbittorrent_username}
              onChange={(e) => updateField("qbittorrent_username", e.target.value)}
              placeholder="admin"
            />
          </div>

          <div className="settings-field">
            <label htmlFor="qbit-pass">qBittorrent API Key (qbt_...) or Password</label>
            <input
              id="qbit-pass"
              type="password"
              value={config.qbittorrent_password}
              onChange={(e) => updateField("qbittorrent_password", e.target.value)}
              placeholder="qbt_... API key or WebUI password"
            />
          </div>
        </div>

        <div className="settings-actions">
          <button
            type="button"
            className="settings-btn settings-btn--primary"
            onClick={handleSave}
            disabled={saving}
          >
            <FaCheck />
            {saving ? "Saving..." : "Save Settings"}
          </button>

          <button
            type="button"
            className="settings-btn"
            onClick={handleDiscoverKeys}
          >
            <FaKey />
            Auto-Detect Local Keys
          </button>

          <button
            type="button"
            className="settings-btn"
            onClick={handleTest}
            disabled={testing}
          >
            <FaStethoscope />
            {testing ? "Testing..." : "Test Connections"}
          </button>
        </div>
      </section>

      {status && (
        <section className="settings-card">
          <h2>System Status</h2>
          <div className="settings-status-grid">
            <div className="settings-status-item">
              <div className="settings-status-item__title">
                <span>Native Player</span>
                <span
                  className={`settings-pill ${
                    status.player_detected ? "settings-pill--ok" : "settings-pill--warn"
                  }`}
                >
                  {status.player_detected ? "Ready" : "Missing"}
                </span>
              </div>
              <span className="settings-status-item__msg">{status.player_message}</span>
            </div>

            <div className="settings-status-item">
              <div className="settings-status-item__title">
                <span>Media Folder</span>
                <span
                  className={`settings-pill ${
                    status.media_dir_exists ? "settings-pill--ok" : "settings-pill--warn"
                  }`}
                >
                  {status.media_dir_exists ? "Found" : "Missing"}
                </span>
              </div>
              <span className="settings-status-item__msg">{status.media_dir}</span>
            </div>

            <div className="settings-status-item">
              <div className="settings-status-item__title">
                <span>Radarr</span>
                <span
                  className={`settings-pill ${
                    status.radarr.reachable ? "settings-pill--ok" : "settings-pill--warn"
                  }`}
                >
                  {status.radarr.reachable ? "Online" : "Not Ready"}
                </span>
              </div>
              <span className="settings-status-item__msg">{status.radarr.message}</span>
            </div>

            <div className="settings-status-item">
              <div className="settings-status-item__title">
                <span>Sonarr</span>
                <span
                  className={`settings-pill ${
                    status.sonarr.reachable ? "settings-pill--ok" : "settings-pill--warn"
                  }`}
                >
                  {status.sonarr.reachable ? "Online" : "Not Ready"}
                </span>
              </div>
              <span className="settings-status-item__msg">{status.sonarr.message}</span>
            </div>

            <div className="settings-status-item">
              <div className="settings-status-item__title">
                <span>TorrServer (Streaming)</span>
                <span
                  className={`settings-pill ${
                    status.torrserver.reachable ? "settings-pill--ok" : "settings-pill--warn"
                  }`}
                >
                  {status.torrserver.reachable ? "Ready" : "Offline"}
                </span>
              </div>
              <span className="settings-status-item__msg">{status.torrserver.message}</span>
            </div>

            <div className="settings-status-item">
              <div className="settings-status-item__title">
                <span>qBittorrent (Downloads)</span>
                <span
                  className={`settings-pill ${
                    status.qbittorrent.reachable ? "settings-pill--ok" : "settings-pill--warn"
                  }`}
                >
                  {status.qbittorrent.reachable ? "Live" : "Optional"}
                </span>
              </div>
              <span className="settings-status-item__msg">{status.qbittorrent.message}</span>
            </div>
          </div>
        </section>
      )}
      </div>
    </div>
  );
}
