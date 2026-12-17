#!/usr/bin/env bash
set -euo pipefail

# ==============================================================================
# OrangePi-Media-Player (Pigeon) — Automated Media Stack & System Setup
# Supports Debian & Ubuntu on both ARM64 (Orange Pi 4 Pro) and x86_64.
#
# Installs & configures:
#   - mpv (native hardware-accelerated video player)
#   - Docker Engine + Docker Compose plugin
#   - Multi-arch stack: TorrServer (RAM streaming), qBittorrent, Prowlarr, Radarr, Sonarr
#   - Radarr/Sonarr root folders (/data/media/{movies,tv}), hardlinks,
#     720p/1080p quality profiles (no Remux-1080p, blocks CAM/TS/TC),
#     and Prowlarr Full-Sync app connections
#   - Pre-seeds Pigeon's local SQLite settings with API keys & media path
# ==============================================================================

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
STACK_DIR="${STACK_DIR:-${SCRIPT_DIR}/media-stack}"
DATA_DIR="${DATA_DIR:-}"
QBIT_USER="${QBIT_USER:-admin}"
QBIT_PASS="${QBIT_PASS:-}"
QBIT_API_KEY="${QBIT_API_KEY:-}"
SKIP_APT=0

usage() {
  cat <<EOF
Usage: ./setup.sh [options]

Options:
  --stack-dir PATH      Directory to install media-stack configs (default: ./media-stack)
  --data-dir PATH       Host directory for downloads & media (default: <stack-dir>/downloads)
  --qbit-user USER      qBittorrent WebUI username (default: admin)
  --qbit-pass PASS      Optional qBittorrent password (auto-wires Radarr & Sonarr download clients)
  --qbit-key KEY        Optional qBittorrent v5.3+ API key (qbt_...) for Pigeon live progress
  --skip-apt            Skip apt package / Docker installation steps
  -h, --help            Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --stack-dir) STACK_DIR="$2"; shift 2 ;;
    --data-dir) DATA_DIR="$2"; shift 2 ;;
    --qbit-user) QBIT_USER="$2"; shift 2 ;;
    --qbit-pass) QBIT_PASS="$2"; shift 2 ;;
    --qbit-key) QBIT_API_KEY="$2"; shift 2 ;;
    --skip-apt) SKIP_APT=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage; exit 1 ;;
  esac
done

if [[ "${EUID}" -eq 0 ]]; then
  SUDO=""
  TARGET_USER="${SUDO_USER:-root}"
else
  SUDO="sudo"
  TARGET_USER="${USER}"
fi

TARGET_UID="$(id -u "${TARGET_USER}")"
TARGET_GID="$(id -g "${TARGET_USER}")"
TARGET_HOME="$(getent passwd "${TARGET_USER}" | cut -d: -f6)"

if [[ -z "${DATA_DIR}" ]]; then
  DATA_DIR="${STACK_DIR}/downloads"
fi

detect_timezone() {
  if [[ -n "${TZ:-}" ]]; then
    echo "${TZ}"
    return
  fi
  if [[ -L /etc/localtime ]]; then
    local tz_path
    tz_path="$(readlink -f /etc/localtime)"
    if [[ "${tz_path}" == */zoneinfo/* ]]; then
      echo "${tz_path#*/zoneinfo/}"
      return
    fi
  fi
  if [[ -f /etc/timezone ]]; then
    tr -d '[:space:]' < /etc/timezone
    return
  fi
  echo "UTC"
}

HOST_TZ="$(detect_timezone)"

log() {
  printf '\n\033[1;33m==>\033[0m %s\n' "$*"
}

# ------------------------------------------------------------------------------
# 1. Install system dependencies (mpv, curl, python3, sqlite3)
# ------------------------------------------------------------------------------
if [[ "${SKIP_APT}" -eq 0 ]]; then
  if command -v apt-get >/dev/null 2>&1; then
    log "Installing system packages (mpv, curl, ca-certificates, python3, sqlite3)..."
    ${SUDO} apt-get update -qq
    ${SUDO} apt-get install -y ca-certificates curl mpv python3 sqlite3
  else
    echo "Warning: apt-get not found; make sure docker, docker compose, mpv, and python3 are installed." >&2
  fi
fi

# ------------------------------------------------------------------------------
# 2. Install Docker Engine + Compose plugin if missing
# ------------------------------------------------------------------------------
if ! command -v docker >/dev/null 2>&1; then
  if [[ "${SKIP_APT}" -eq 1 ]] || ! command -v apt-get >/dev/null 2>&1; then
    echo "Error: docker is not installed. Re-run without --skip-apt or install Docker manually." >&2
    exit 1
  fi

  # shellcheck disable=SC1091
  source /etc/os-release
  DISTRO_ID="${ID:-debian}"
  if [[ "${DISTRO_ID}" != "debian" && "${DISTRO_ID}" != "ubuntu" ]]; then
    if [[ "${ID_LIKE:-}" == *ubuntu* ]]; then
      DISTRO_ID="ubuntu"
    else
      DISTRO_ID="debian"
    fi
  fi
  CODENAME="${VERSION_CODENAME:-bookworm}"
  ARCH="$(dpkg --print-architecture)"

  log "Installing Docker Engine for ${DISTRO_ID} (${CODENAME}, ${ARCH})..."
  ${SUDO} install -m 0755 -d /etc/apt/keyrings
  ${SUDO} curl -fsSL "https://download.docker.com/linux/${DISTRO_ID}/gpg" -o /etc/apt/keyrings/docker.asc
  ${SUDO} chmod a+r /etc/apt/keyrings/docker.asc

  echo "deb [arch=${ARCH} signed-by=/etc/apt/keyrings/docker.asc] https://download.docker.com/linux/${DISTRO_ID} ${CODENAME} stable" \
    | ${SUDO} tee /etc/apt/sources.list.d/docker.list >/dev/null

  ${SUDO} apt-get update -qq
  ${SUDO} apt-get install -y docker-ce docker-ce-cli containerd.io docker-buildx-plugin docker-compose-plugin
fi

log "Ensuring Docker service is running and ${TARGET_USER} is in the docker group..."
${SUDO} systemctl enable --now docker
if ! id -nG "${TARGET_USER}" | grep -qw docker; then
  ${SUDO} usermod -aG docker "${TARGET_USER}"
  ADDED_DOCKER_GROUP=1
else
  ADDED_DOCKER_GROUP=0
fi

run_docker_compose() {
  if docker info >/dev/null 2>&1; then
    docker compose -f "${STACK_DIR}/compose.yaml" "$@"
  else
    ${SUDO} docker compose -f "${STACK_DIR}/compose.yaml" "$@"
  fi
}

# ------------------------------------------------------------------------------
# 3. Prepare media-stack directory, compose.yaml, .env, vpn.env, and folders
# ------------------------------------------------------------------------------
log "Preparing media-stack in ${STACK_DIR} (DATA_DIR=${DATA_DIR}, TZ=${HOST_TZ})..."
mkdir -p \
  "${STACK_DIR}/config/gluetun" \
  "${STACK_DIR}/config/qbittorrent/qBittorrent" \
  "${STACK_DIR}/config/prowlarr" \
  "${STACK_DIR}/config/radarr" \
  "${STACK_DIR}/config/sonarr" \
  "${STACK_DIR}/config/torrserver" \
  "${DATA_DIR}/torrents/movies" \
  "${DATA_DIR}/torrents/tv" \
  "${DATA_DIR}/torrents/incomplete" \
  "${DATA_DIR}/media/movies" \
  "${DATA_DIR}/media/tv"

if [[ "${STACK_DIR}" != "${SCRIPT_DIR}/media-stack" ]]; then
  cp -n "${SCRIPT_DIR}/media-stack/compose.yaml" "${STACK_DIR}/compose.yaml"
  cp -n "${SCRIPT_DIR}/media-stack/vpn.env.example" "${STACK_DIR}/vpn.env.example"
  cp -n "${SCRIPT_DIR}/media-stack/.env.example" "${STACK_DIR}/.env.example"
fi

if [[ ! -f "${STACK_DIR}/.env" ]]; then
  cat > "${STACK_DIR}/.env" <<EOF
PUID=${TARGET_UID}
PGID=${TARGET_GID}
TZ=${HOST_TZ}
DATA_DIR=${DATA_DIR}
EOF
fi

if [[ ! -f "${STACK_DIR}/vpn.env" ]]; then
  cp "${SCRIPT_DIR}/media-stack/vpn.env.example" "${STACK_DIR}/vpn.env"
fi

# Pre-configure qBittorrent save paths so torrents land on the shared /data mount
QBIT_CONF="${STACK_DIR}/config/qbittorrent/qBittorrent/qBittorrent.conf"
if [[ ! -f "${QBIT_CONF}" ]]; then
  cat > "${QBIT_CONF}" <<'EOF'
[BitTorrent]
Session\DefaultSavePath=/data/torrents/
Session\TempPath=/data/torrents/incomplete/
Session\TempPathEnabled=true

[LegalNotice]
Accepted=true
EOF
else
  sed -i 's|^Session\\DefaultSavePath=/downloads/.*|Session\\DefaultSavePath=/data/torrents/|' "${QBIT_CONF}"
  sed -i 's|^Session\\TempPath=/downloads/.*|Session\\TempPath=/data/torrents/incomplete/|' "${QBIT_CONF}"
fi

# ------------------------------------------------------------------------------
# 4. Pull images and start containers
# ------------------------------------------------------------------------------
log "Pulling and starting TorrServer, qBittorrent, Prowlarr, Radarr, and Sonarr..."
run_docker_compose pull
run_docker_compose up -d

# ------------------------------------------------------------------------------
# 5. Wait for services & auto-configure Radarr, Sonarr, Prowlarr, and Pigeon DB
# ------------------------------------------------------------------------------
log "Waiting for Radarr, Sonarr, and Prowlarr to initialize and applying automatic configuration..."
python3 - "${STACK_DIR}" "${DATA_DIR}" "${TARGET_HOME}" "${QBIT_USER}" "${QBIT_PASS}" "${QBIT_API_KEY}" <<'PY'
import json
import os
import sqlite3
import sys
import time
import urllib.error
import urllib.request
import xml.etree.ElementTree as ET
from pathlib import Path

stack_dir = Path(sys.argv[1])
data_dir = Path(sys.argv[2])
target_home = Path(sys.argv[3])
qbit_user = sys.argv[4]
qbit_pass = sys.argv[5]
qbit_api_key = sys.argv[6]

def wait_for_api_key(service: str, timeout: int = 90) -> str:
    cfg = stack_dir / "config" / service / "config.xml"
    deadline = time.time() + timeout
    while time.time() < deadline:
        if cfg.is_file():
            try:
                key = ET.parse(cfg).findtext("ApiKey", "").strip()
                if key:
                    return key
            except Exception:
                pass
        time.sleep(2)
    raise RuntimeError(f"Timed out waiting for {cfg}")

def api(url: str, key: str, method: str = "GET", data=None):
    headers = {"X-Api-Key": key}
    body = None
    if data is not None:
        headers["Content-Type"] = "application/json"
        body = json.dumps(data).encode()
    req = urllib.request.Request(url, data=body, headers=headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=15) as r:
            raw = r.read().decode()
            return r.status, (json.loads(raw) if raw else None)
    except urllib.error.HTTPError as e:
        return e.code, e.read().decode()

def wait_for_service(name: str, url: str, key: str, timeout: int = 90):
    deadline = time.time() + timeout
    while time.time() < deadline:
        try:
            st, _ = api(url, key)
            if 200 <= st < 300:
                print(f"  [ok] {name} is ready")
                return
        except Exception:
            pass
        time.sleep(2)
    raise RuntimeError(f"Timed out waiting for {name} at {url}")

radarr_key = wait_for_api_key("radarr")
sonarr_key = wait_for_api_key("sonarr")
prowlarr_key = wait_for_api_key("prowlarr")

wait_for_service("Radarr", "http://localhost:7878/api/v3/system/status", radarr_key)
wait_for_service("Sonarr", "http://localhost:8989/api/v3/system/status", sonarr_key)
wait_for_service("Prowlarr", "http://localhost:9696/api/v1/system/status", prowlarr_key)

# --- Radarr & Sonarr: Root Folders + Hardlink Media Management ---
for name, port, key, root_path in [
    ("Radarr", 7878, radarr_key, "/data/media/movies"),
    ("Sonarr", 8989, sonarr_key, "/data/media/tv"),
]:
    base = f"http://localhost:{port}"
    _, rfs = api(f"{base}/api/v3/rootfolder", key)
    if not any(f.get("path") == root_path for f in (rfs or [])):
        st, _ = api(f"{base}/api/v3/rootfolder", key, "POST", {"path": root_path})
        print(f"  [ok] {name}: added root folder {root_path} (HTTP {st})")

    st, mm = api(f"{base}/api/v3/config/mediamanagement", key)
    if st == 200 and isinstance(mm, dict):
        mm["copyUsingHardlinks"] = True
        mm["skipFreeSpaceCheckWhenImporting"] = True
        st2, _ = api(f"{base}/api/v3/config/mediamanagement", key, "PUT", mm)
        print(f"  [ok] {name}: enabled hardlinks & fast import check (HTTP {st2})")

# --- Radarr: Block CAM/TS/TC Custom Format + 720p/1080p Profile (no Remux) ---
_, cfs = api("http://localhost:7878/api/v3/customformat", radarr_key)
cam_cf = next((c for c in (cfs or []) if c.get("name") == "Block CAM/TS/TC"), None)
if not cam_cf:
    st, cam_cf = api(
        "http://localhost:7878/api/v3/customformat",
        radarr_key,
        "POST",
        {
            "name": "Block CAM/TS/TC",
            "includeCustomFormatWhenRenaming": False,
            "specifications": [
                {
                    "name": "CAM/TS/TC/Screener Regex",
                    "implementation": "ReleaseTitleSpecification",
                    "negate": False,
                    "required": True,
                    "fields": [
                        {
                            "name": "value",
                            "value": r"(?i)\b(CAM|HDCAM|CAMRip|HD-?CAM|TS|HDTS|HD-?TS|TELESYNC|TC|TELECINE|WORKPRINT|DVDSCR|SCREENER|SCR|R5|HQCAM)\b",
                        }
                    ],
                }
            ],
        },
    )
    print(f"  [ok] Radarr: created 'Block CAM/TS/TC' custom format (HTTP {st})")

_, profiles = api("http://localhost:7878/api/v3/qualityprofile", radarr_key)
hd_profile = next((p for p in (profiles or []) if p.get("name") == "HD - 720p/1080p"), None)
if hd_profile:
    for item in hd_profile.get("items", []):
        qname = (item.get("quality") or {}).get("name") or item.get("name") or ""
        if qname == "Remux-1080p":
            item["allowed"] = False
    if isinstance(cam_cf, dict) and "id" in cam_cf:
        hd_profile["minFormatScore"] = 0
        f_items = hd_profile.get("formatItems") or []
        updated = False
        for fi in f_items:
            if fi.get("format") == cam_cf["id"]:
                fi["score"] = -10000
                updated = True
        if not updated:
            f_items.append({"format": cam_cf["id"], "name": cam_cf["name"], "score": -10000})
        hd_profile["formatItems"] = f_items
    st, _ = api(
        f"http://localhost:7878/api/v3/qualityprofile/{hd_profile['id']}",
        radarr_key,
        "PUT",
        hd_profile,
    )
    print(f"  [ok] Radarr: configured 'HD - 720p/1080p' profile (no CAM / no Remux) (HTTP {st})")

# --- Prowlarr: Link Radarr & Sonarr with Full Sync ---
_, apps = api("http://localhost:9696/api/v1/applications", prowlarr_key)
existing_impls = {a.get("implementation") for a in (apps or [])}
_, schemas = api("http://localhost:9696/api/v1/applications/schema", prowlarr_key)

for impl, app_name, base_url, app_key in [
    ("Radarr", "Radarr", "http://radarr:7878", radarr_key),
    ("Sonarr", "Sonarr", "http://sonarr:8989", sonarr_key),
]:
    if impl in existing_impls:
        print(f"  [ok] Prowlarr: {app_name} app already linked")
        continue
    schema = next((s for s in (schemas or []) if s.get("implementation") == impl), None)
    if not schema:
        continue
    payload = dict(schema)
    payload["name"] = app_name
    payload["syncLevel"] = "fullSync"
    for field in payload.get("fields", []):
        if field.get("name") == "prowlarrUrl":
            field["value"] = "http://prowlarr:9696"
        elif field.get("name") == "baseUrl":
            field["value"] = base_url
        elif field.get("name") == "apiKey":
            field["value"] = app_key
    st, res = api("http://localhost:9696/api/v1/applications", prowlarr_key, "POST", payload)
    print(f"  [ok] Prowlarr: linked {app_name} with fullSync (HTTP {st})")
    if st >= 400:
        print(f"       warning: {res}")

# --- Optional: Wire qBittorrent in Radarr & Sonarr if --qbit-pass was supplied ---
if qbit_pass:
    for name, port, key, cat_field, category in [
        ("Radarr", 7878, radarr_key, "movieCategory", "movies"),
        ("Sonarr", 8989, sonarr_key, "tvCategory", "tv"),
    ]:
        base = f"http://localhost:{port}"
        _, clients = api(f"{base}/api/v3/downloadclient", key)
        if any(c.get("implementation") == "QBittorrent" for c in (clients or [])):
            print(f"  [ok] {name}: qBittorrent download client already configured")
            continue
        _, dc_schemas = api(f"{base}/api/v3/downloadclient/schema", key)
        qb_schema = next((s for s in (dc_schemas or []) if s.get("implementation") == "QBittorrent"), None)
        if not qb_schema:
            continue
        payload = dict(qb_schema)
        payload["name"] = "qBittorrent"
        payload["enable"] = True
        for field in payload.get("fields", []):
            fname = field.get("name")
            if fname == "host":
                field["value"] = "qbittorrent"
            elif fname == "port":
                field["value"] = 8080
            elif fname == "username":
                field["value"] = qbit_user
            elif fname == "password":
                field["value"] = qbit_pass
            elif fname == cat_field:
                field["value"] = category
        st, res = api(f"{base}/api/v3/downloadclient", key, "POST", payload)
        print(f"  [ok] {name}: added qBittorrent download client (HTTP {st})")
        if st >= 400:
            print(f"       warning: {res}")

# --- Configure TorrServer for RAM-only streaming (no disk writes) ---
def wait_for_torrserver(timeout: int = 45) -> bool:
    deadline = time.time() + timeout
    while time.time() < deadline:
        try:
            with urllib.request.urlopen("http://localhost:8090/echo", timeout=5) as r:
                if r.status < 400:
                    return True
        except Exception:
            pass
        time.sleep(1.5)
    return False

if wait_for_torrserver():
    try:
        req = urllib.request.Request(
            "http://localhost:8090/settings",
            data=json.dumps({"action": "get"}).encode(),
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        with urllib.request.urlopen(req, timeout=10) as r:
            ts_sets = json.loads(r.read().decode())
        ts_sets["UseDisk"] = False
        ts_sets["CacheSize"] = 67108864
        ts_sets["PreloadCache"] = 15
        ts_sets["ConnectionsLimit"] = 40
        ts_sets["RemoveCacheOnDrop"] = True
        req2 = urllib.request.Request(
            "http://localhost:8090/settings",
            data=json.dumps({"action": "set", "sets": ts_sets}).encode(),
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        with urllib.request.urlopen(req2, timeout=10):
            pass
        print("  [ok] TorrServer: configured 64 MiB RAM-only streaming cache (UseDisk=false)")
    except Exception as exc:
        print(f"  [warn] TorrServer settings update skipped: {exc}")
else:
    print("  [warn] TorrServer did not respond on :8090 within 45s")

# --- Pre-seed Pigeon SQLite app_settings ---
pigeon_dir = target_home / ".local" / "share" / "com.pigeon"
pigeon_dir.mkdir(parents=True, exist_ok=True)
pigeon_db = pigeon_dir / "pigeon.db"
conn = sqlite3.connect(pigeon_db)
conn.execute(
    "CREATE TABLE IF NOT EXISTS app_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL)"
)
settings = {
    "media_dir": str((data_dir / "media").resolve()),
    "radarr_url": "http://localhost:7878",
    "radarr_api_key": radarr_key,
    "sonarr_url": "http://localhost:8989",
    "sonarr_api_key": sonarr_key,
    "qbittorrent_url": "http://localhost:8080",
    "qbittorrent_username": qbit_user,
    "torrserver_url": "http://localhost:8090",
    "player_command": "auto",
}
if qbit_api_key:
    settings["qbittorrent_password"] = qbit_api_key
elif qbit_pass:
    settings["qbittorrent_password"] = qbit_pass

for k, v in settings.items():
    conn.execute(
        "INSERT INTO app_settings (key, value) VALUES (?, ?) "
        "ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        (k, v),
    )
conn.commit()
conn.close()
print(f"  [ok] Pigeon settings seeded in {pigeon_db}")
PY

# Fix ownership if run via sudo
if [[ "${EUID}" -eq 0 && "${TARGET_USER}" != "root" ]]; then
  chown -R "${TARGET_UID}:${TARGET_GID}" "${STACK_DIR}" "${DATA_DIR}" "${TARGET_HOME}/.local/share/com.pigeon" 2>/dev/null || true
fi

# Extract temporary qBittorrent WebUI password if present in logs
TEMP_QBIT_PASS="$(run_docker_compose logs qbittorrent 2>/dev/null | grep -oE 'temporary password is provided for this session: [^[:space:]]+' | tail -n 1 | awk '{print $NF}' || true)"

echo ""
echo "=============================================================================="
echo " Setup Complete!"
echo "=============================================================================="
echo " Services running:"
echo "   - TorrServer  : http://localhost:8090 (RAM streaming)"
echo "   - qBittorrent : http://localhost:8080"
echo "   - Prowlarr    : http://localhost:9696"
echo "   - Radarr      : http://localhost:7878"
echo "   - Sonarr      : http://localhost:8989"
echo "   - Media folder: ${DATA_DIR}/media"
if [[ -n "${TEMP_QBIT_PASS}" ]]; then
  echo ""
  echo " qBittorrent first-time login:"
  echo "   Username: ${QBIT_USER}"
  echo "   Temp password: ${TEMP_QBIT_PASS}"
fi
if [[ "${ADDED_DOCKER_GROUP}" -eq 1 ]]; then
  echo ""
  echo " Note: ${TARGET_USER} was added to the 'docker' group."
  echo " Run 'newgrp docker' or log out and back in to run docker without sudo."
fi
echo ""
echo " Remaining manual steps are documented in setup.readme"
echo "=============================================================================="
