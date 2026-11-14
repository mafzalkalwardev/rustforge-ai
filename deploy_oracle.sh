#!/usr/bin/env bash
#
# RustForge AI - deployment script for Ubuntu 24.04 LTS on ARM64.
#
# Target platform: Oracle Cloud Free Tier (aarch64 Ampere A1, 4 OCPU, 24 GB RAM).
#
# The script installs:
#   * the Rust toolchain (minimal profile, aarch64 target)
#   * the RustForge server (built from this repository)
#   * llama.cpp as the local inference backend (CPU only, NEON)
#   * systemd units with Restart=always for both services
#   * an optional SearXNG container for the web_search tool
#   * a ufw rule that only exposes port 11434 to the Tailscale range
#
# Usage:
#   sudo ./deploy_oracle.sh [options]
#
#   --skip-build        do not rebuild the RustForge server
#   --skip-llama        do not install llama.cpp
#   --skip-searxng      do not install the SearXNG container
#   --skip-firewall     do not touch ufw
#   --install-dir DIR   installation prefix (default /opt/rustforge)
#   --models-dir DIR    directory holding the GGUF models (default <prefix>/models)
#   --deep-model FILE   file name of the deep GGUF model
#   --fast-model FILE   file name of the fast GGUF model
#   --model-url URL     URL the deep model is downloaded from
#   --fast-model-url URL  URL the fast model is downloaded from
#   --bind ADDR         address the gateway binds to (default 100.64.0.1:11434)
#   -h, --help          show this help

set -euo pipefail

# ------------------------------------------------------------------ defaults
PREFIX="/opt/rustforge"
MODELS_DIR="${PREFIX}/models"
STATE_DIR="/var/lib/rustforge"
CONFIG_DIR="/etc/rustforge"
BIND_ADDR="100.64.0.1:11434"
DEEP_MODEL="qwen2.5-coder-14b-instruct-q4_k_m.gguf"
FAST_MODEL="qwen2.5-coder-3b-instruct-q4_k_m.gguf"
MODEL_URL="https://huggingface.co/Qwen/Qwen2.5-Coder-14B-Instruct-GGUF/resolve/main/qwen2.5-coder-14b-instruct-q4_k_m.gguf"
FAST_MODEL_URL="https://huggingface.co/Qwen/Qwen2.5-Coder-3B-Instruct-GGUF/resolve/main/qwen2.5-coder-3b-instruct-q4_k_m.gguf"
SKIP_BUILD=0
SKIP_LLAMA=0
SKIP_SEARXNG=0
SKIP_FIREWALL=0
SERVICE_USER="rustforge"
LLAMA_REPO="https://github.com/ggml-org/llama.cpp"
RUSTUP_PROFILE="minimal"

# ------------------------------------------------------------------ logging
if [ -t 1 ]; then
    C_RESET=$'\033[0m'; C_BLUE=$'\033[1;34m'; C_GREEN=$'\033[1;32m'
    C_YELLOW=$'\033[1;33m'; C_RED=$'\033[1;31m'
else
    C_RESET=""; C_BLUE=""; C_GREEN=""; C_YELLOW=""; C_RED=""
fi

log()  { printf '%s==>%s %s\n' "${C_BLUE}" "${C_RESET}" "$*"; }
ok()   { printf '%s[ ok ]%s %s\n' "${C_GREEN}" "${C_RESET}" "$*"; }
warn() { printf '%s[warn]%s %s\n' "${C_YELLOW}" "${C_RESET}" "$*" >&2; }
die()  { printf '%s[fail]%s %s\n' "${C_RED}" "${C_RESET}" "$*" >&2; exit 1; }

usage() {
    sed -n '2,40p' "$0" | sed 's/^# \{0,1\}//'
    exit 0
}

# -------------------------------------------------------------- arguments
while [ $# -gt 0 ]; do
    case "$1" in
        --skip-build)      SKIP_BUILD=1 ;;
        --skip-llama)      SKIP_LLAMA=1 ;;
        --skip-searxng)    SKIP_SEARXNG=1 ;;
        --skip-firewall)   SKIP_FIREWALL=1 ;;
        --install-dir)     PREFIX="$2"; MODELS_DIR="${PREFIX}/models"; shift ;;
        --models-dir)      MODELS_DIR="$2"; shift ;;
        --bind)            BIND_ADDR="$2"; shift ;;
        --deep-model)      DEEP_MODEL="$2"; shift ;;
        --fast-model)      FAST_MODEL="$2"; shift ;;
        --model-url)       MODEL_URL="$2"; shift ;;
        --fast-model-url)  FAST_MODEL_URL="$2"; shift ;;
        -h|--help)         usage ;;
        *)                 die "unknown option: $1 (see --help)" ;;
    esac
    shift
done

# -------------------------------------------------------------- preflight
if [ "$(id -u)" -ne 0 ]; then
    die "this script must run as root (use sudo)"
fi

# systemd-run does not set HOME, and `set -u` would abort on the first use.
if [ -z "${HOME:-}" ]; then
    export HOME=/root
fi
export PATH="${HOME}/.cargo/bin:${PATH}"

if [ -r /etc/os-release ]; then
    # shellcheck disable=SC1091
    . /etc/os-release
    if [ "${ID:-}" != "ubuntu" ]; then
        warn "this script targets Ubuntu 24.04, detected ${PRETTY_NAME:-unknown}"
    elif [ "${VERSION_ID:-}" != "24.04" ]; then
        warn "this script targets Ubuntu 24.04, detected ${VERSION_ID:-unknown}"
    fi
fi

ARCH="$(uname -m)"
if [ "${ARCH}" != "aarch64" ] && [ "${ARCH}" != "arm64" ]; then
    warn "this script targets aarch64 (ARM64), detected ${ARCH}; the build will continue but performance may suffer"
fi

log "RustForge AI deployment"
log "  prefix     : ${PREFIX}"
log "  models     : ${MODELS_DIR}"
log "  bind       : ${BIND_ADDR}"
log "  architecture: ${ARCH}"

# The documented default is a Tailscale address. On a host that is not on
# Tailscale, bind loopback so the gateway never listens on the public NIC.
if [ "${BIND_ADDR}" = "100.64.0.1:11434" ]; then
    if command -v tailscale >/dev/null 2>&1; then
        TS_IP="$(tailscale ip -4 2>/dev/null | head -n 1 || true)"
        if [ -n "${TS_IP}" ]; then
            BIND_ADDR="${TS_IP}:11434"
            log "tailscale detected, binding ${BIND_ADDR}"
        fi
    fi
    if [ "${BIND_ADDR}" = "100.64.0.1:11434" ]; then
        BIND_ADDR="127.0.0.1:11434"
        warn "tailscale is not available; binding the gateway to 127.0.0.1 only"
    fi
fi

# Leave one core free for services that already run on a shared host.
JOBS="$(nproc)"
if [ "${JOBS}" -gt 2 ]; then
    JOBS="$((JOBS - 1))"
fi

# -------------------------------------------------------------- packages
log "installing system packages"
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y --no-install-recommends \
    build-essential cmake pkg-config libssl-dev ca-certificates \
    curl wget git unzip zip jq sqlite3 pkg-config \
    ufw python3 python3-venv \
    >/dev/null
ok "system packages installed"

# -------------------------------------------------------------- rust
if ! command -v cargo >/dev/null 2>&1; then
    log "installing the Rust toolchain (${RUSTUP_PROFILE} profile)"
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
        | sh -s -- -y --profile "${RUSTUP_PROFILE}" --default-toolchain stable --no-modify-path
    # shellcheck disable=SC1091
    . "${HOME}/.cargo/env"
    ok "rust installed ($(rustc --version))"
else
    log "rust already installed ($(rustc --version))"
fi

# -------------------------------------------------------------- user and dirs
log "creating the service account and directories"
if ! id -u "${SERVICE_USER}" >/dev/null 2>&1; then
    useradd --system --create-home --home-dir "/home/${SERVICE_USER}" \
        --shell /usr/sbin/nologin "${SERVICE_USER}"
fi
install -d -o "${SERVICE_USER}" -g "${SERVICE_USER}" -m 0755 "${PREFIX}" "${MODELS_DIR}"
install -d -o "${SERVICE_USER}" -g "${SERVICE_USER}" -m 0750 "${STATE_DIR}"
install -d -o root -g "${SERVICE_USER}" -m 0750 "${CONFIG_DIR}"
ok "directories ready"

# -------------------------------------------------------------- build server
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [ "${SKIP_BUILD}" -eq 0 ]; then
    log "building the RustForge server (release)"
    if [ ! -f "${REPO_ROOT}/Cargo.toml" ]; then
        die "Cargo.toml not found in ${REPO_ROOT}; run this script from the repository"
    fi
    export CARGO_TERM_COLOR=always
    # --locked keeps the build reproducible; fall back when no lockfile exists.
    if [ -f "${REPO_ROOT}/Cargo.lock" ]; then
        (cd "${REPO_ROOT}" && nice -n 10 cargo build --release --locked --bin rustforge-server -j "${JOBS}")
    else
        (cd "${REPO_ROOT}" && nice -n 10 cargo build --release --bin rustforge-server -j "${JOBS}")
    fi
    install -m 0755 "${REPO_ROOT}/target/release/rustforge-server" /usr/local/bin/rustforge-server
    ok "rustforge-server installed"
else
    log "skipping the server build"
fi

# -------------------------------------------------------------- configuration
ENV_FILE="${CONFIG_DIR}/rustforge.env"
if [ ! -f "${ENV_FILE}" ]; then
    log "creating ${ENV_FILE}"
    API_TOKEN="$(head -c 32 /dev/urandom | base64 | tr -d '/+=' | head -c 48)"
    cat > "${ENV_FILE}" <<EOF
# RustForge AI - generated by deploy_oracle.sh on $(date -u +%Y-%m-%dT%H:%M:%SZ)
RF_BIND_ADDR=${BIND_ADDR}
RF_API_TOKEN=${API_TOKEN}
RF_ALLOW_PUBLIC_BIND=false

RF_DATABASE_PATH=${STATE_DIR}/rustforge.db
RF_IMAGE_DIR=${STATE_DIR}/images
RF_MAX_BODY_BYTES=8388608
RF_SESSION_TTL_HOURS=72

RF_LLAMA_BASE_URL=http://127.0.0.1:11435
RF_MODEL_FAST=${FAST_MODEL%.gguf}
RF_MODEL_DEEP=${DEEP_MODEL%.gguf}
RF_FAST_MAX_PROMPT_TOKENS=512
RF_UPSTREAM_TIMEOUT_SECS=600
RF_AGENT_LOOP=true
RF_AGENT_MAX_ROUNDS=4

RF_SEARXNG_URL=http://127.0.0.1:8080
RF_TELEGRAM_BOT_TOKEN=
RF_TELEGRAM_CHAT_ID=
RF_X_BEARER_TOKEN=
RF_LINKEDIN_ACCESS_TOKEN=
RF_LINKEDIN_AUTHOR_URN=
RF_GITHUB_TOKEN=
RF_GITHUB_DEFAULT_REPO=
RF_IMAGE_ENDPOINT=https://image.pollinations.ai/prompt

RF_SCHEDULER_ENABLED=true
RF_SCHEDULER_CRON=15 * * * * *
RUST_LOG=info
EOF
    chmod 0640 "${ENV_FILE}"
    chown root:"${SERVICE_USER}" "${ENV_FILE}"
    ok "configuration written (API token stored in ${ENV_FILE})"
else
    log "keeping the existing ${ENV_FILE}"
fi

# -------------------------------------------------------------- llama.cpp
if [ "${SKIP_LLAMA}" -eq 0 ]; then
    log "installing llama.cpp (CPU only, ARM NEON)"
    apt-get install -y --no-install-recommends libcurl4-openssl-dev >/dev/null 2>&1 || true
    if [ ! -d /opt/llama.cpp ]; then
        git clone --depth 1 "${LLAMA_REPO}" /opt/llama.cpp
    else
        log "updating the existing llama.cpp checkout"
        (cd /opt/llama.cpp && git pull --ff-only) || warn "could not update llama.cpp, keeping the current checkout"
    fi
    cmake -S /opt/llama.cpp -B /opt/llama.cpp/build \
        -DCMAKE_BUILD_TYPE=Release \
        -DCMAKE_INSTALL_PREFIX=/usr/local \
        -DBUILD_SHARED_LIBS=OFF \
        -DLLAMA_CURL=OFF \
        -DLLAMA_BUILD_TESTS=OFF \
        -DLLAMA_BUILD_EXAMPLES=OFF \
        -DLLAMA_BUILD_SERVER=ON \
        -DGGML_NATIVE=OFF \
        -DGGML_OPENMP=ON \
        -DGGML_CPU_ARM_ARCH=armv8.2-a+dotprod+fp16 \
        >/dev/null
    nice -n 10 cmake --build /opt/llama.cpp/build --config Release -j "${JOBS}" --target llama-server >/dev/null
    install -m 0755 /opt/llama.cpp/build/bin/llama-server /usr/local/bin/llama-server
    install -d -m 0755 "${PREFIX}/bin"
    ok "llama-server installed"
else
    log "skipping the llama.cpp installation"
fi

# ----------------------------------------------------- llama launcher
# Pick router mode when this llama.cpp build supports it, so the 3B and 14B
# files share one process and only one model stays resident.
write_llama_launcher() {
    local help args deep
    help="$(/usr/local/bin/llama-server --help 2>&1 || true)"
    args=(--host 127.0.0.1 --port 11435 --ctx-size 8192 --threads "${JOBS}" --batch-size 512)
    if grep -q -- '--jinja' <<<"${help}"; then
        args+=(--jinja)
    fi
    if grep -q -- '--cache-type-k' <<<"${help}"; then
        args+=(--cache-type-k q8_0 --cache-type-v q8_0)
    fi
    if grep -q -- '--models-dir' <<<"${help}"; then
        args=(--models-dir "${MODELS_DIR}" "${args[@]}")
        if grep -q -- '--models-max' <<<"${help}"; then
            args+=(--models-max 2)
        fi
    else
        deep="${MODELS_DIR}/${DEEP_MODEL}"
        args=(-m "${deep}" "${args[@]}")
        warn "this llama.cpp build has no --models-dir; only the deep model will be loaded"
    fi

    local launcher="${PREFIX}/bin/start-llama.sh"
    {
        echo "#!/bin/bash"
        echo "set -euo pipefail"
        printf 'exec /usr/local/bin/llama-server'
        printf ' %q' "${args[@]}"
        echo
    } > "${launcher}"
    chmod 0755 "${launcher}"
    ok "llama launcher written to ${launcher}"
}

if [ "${SKIP_LLAMA}" -eq 0 ]; then
    write_llama_launcher
fi

# -------------------------------------------------------------- models
download_model() {
    local url="$1" target="$2"
    if [ -z "${url}" ]; then
        return 0
    fi
    if [ -f "${target}" ]; then
        log "model already present: $(basename "${target}")"
        return 0
    fi
    log "downloading $(basename "${target}")"
    curl -fL --retry 3 --retry-delay 5 -o "${target}.part" "${url}"
    mv "${target}.part" "${target}"
    chown "${SERVICE_USER}:${SERVICE_USER}" "${target}"
}

download_model "${MODEL_URL}" "${MODELS_DIR}/${DEEP_MODEL}"
download_model "${FAST_MODEL_URL}" "${MODELS_DIR}/${FAST_MODEL}"
chown -R "${SERVICE_USER}:${SERVICE_USER}" "${MODELS_DIR}"

if [ ! -f "${MODELS_DIR}/${DEEP_MODEL}" ]; then
    warn "the deep model ${DEEP_MODEL} is missing; download it manually into ${MODELS_DIR}"
    warn "example: huggingface.co/Qwen/Qwen2.5-Coder-14B-Instruct-GGUF -> ${MODELS_DIR}/${DEEP_MODEL}"
fi

# -------------------------------------------------------------- systemd
log "installing the systemd units"
install -m 0644 "${REPO_ROOT}/deploy/rustforge-server.service" /etc/systemd/system/rustforge-server.service
if [ -f "${REPO_ROOT}/deploy/llama-server.service" ]; then
    install -m 0644 "${REPO_ROOT}/deploy/llama-server.service" /etc/systemd/system/llama-server.service
fi
install -m 0640 "${REPO_ROOT}/deploy/llama-server.env.example" "${CONFIG_DIR}/llama-server.env" || true
systemctl daemon-reload
ok "systemd units installed"

# -------------------------------------------------------------- searxng
if [ "${SKIP_SEARXNG}" -eq 0 ]; then
    if command -v docker >/dev/null 2>&1; then
        log "installing the SearXNG container"
        install -d -o "${SERVICE_USER}" -g "${SERVICE_USER}" -m 0755 "${PREFIX}/searxng"
        cat > "${PREFIX}/searxng/docker-compose.yml" <<'EOF'
services:
  searxng:
    image: searxng/searxng:latest
    container_name: rustforge-searxng
    restart: unless-stopped
    ports:
      - "127.0.0.1:8080:8080"
    volumes:
      - ./searxng-data:/etc/searxng
    environment:
      - SEARXNG_BASE_URL=http://localhost:8080/
EOF
        install -d -o "${SERVICE_USER}" -g "${SERVICE_USER}" -m 0755 "${PREFIX}/searxng/searxng-data"
        SEARX_SECRET="$(head -c 32 /dev/urandom | base64 | tr -d '/+=' | head -c 48)"
        cat > "${PREFIX}/searxng/searxng-data/settings.yml" <<EOF
use_default_settings: true
server:
  secret_key: "${SEARX_SECRET}"
  bind_address: "0.0.0.0"
  port: 8080
  limiter: false
search:
  formats:
    - html
    - json
EOF
        chown -R "${SERVICE_USER}:${SERVICE_USER}" "${PREFIX}/searxng"
        (cd "${PREFIX}/searxng" && docker compose up -d) || warn "failed to start SearXNG"
        ok "SearXNG container configured"
    else
        warn "docker is not installed; skipping the SearXNG container"
    fi
fi

# -------------------------------------------------------------- firewall
if [ "${SKIP_FIREWALL}" -eq 0 ]; then
    log "configuring the firewall"
    # Never enable ufw on a host that is not already using it. Doing so would
    # drop SSH, HTTP and any other public service that this machine runs.
    if ufw status 2>/dev/null | grep -q "Status: active"; then
        ufw allow from 100.64.0.0/10 to any port 11434 proto tcp >/dev/null 2>&1 || warn "could not add the ufw rule"
        ok "ufw already active; port 11434 is limited to the Tailscale range"
    else
        warn "ufw is inactive; left the host firewall untouched"
        warn "the gateway must stay on a loopback or Tailscale address"
    fi
fi

# -------------------------------------------------------------- services
log "starting the services"
systemctl enable rustforge-server >/dev/null 2>&1 || true
if [ "${SKIP_LLAMA}" -eq 0 ]; then
    systemctl enable llama-server >/dev/null 2>&1 || true
    systemctl restart llama-server || warn "llama-server failed to start, check: journalctl -u llama-server"
fi
systemctl restart rustforge-server || warn "rustforge-server failed to start, check: journalctl -u rustforge-server"

sleep 2
if systemctl is-active --quiet rustforge-server; then
    log "removing build trees to free disk"
    rm -rf "${REPO_ROOT}/target" /opt/llama.cpp/build
fi
ok "deployment finished"
echo
echo "  gateway   : http://${BIND_ADDR}/v1"
echo "  api token : stored in ${ENV_FILE}"
echo "  health    : curl -H \"Authorization: Bearer \$(grep RF_API_TOKEN ${ENV_FILE} | cut -d= -f2)\" http://${BIND_ADDR}/healthz"
echo
systemctl --no-pager --lines=0 status rustforge-server || true
