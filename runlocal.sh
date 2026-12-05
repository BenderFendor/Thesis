#!/usr/bin/env bash
# Run the Rust backend and Next.js frontend. Dependencies must already be installed.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BACKEND_DIR="$ROOT_DIR/backend"
FRONTEND_DIR="$ROOT_DIR/frontend"
BACKEND_PORT="${BACKEND_PORT:-8000}"
FRONTEND_PORT="${FRONTEND_PORT:-3000}"
RUST_PROFILE="${RUST_PROFILE:-dev}"
RUST_FEATURES="${RUST_FEATURES-local-embeddings}"
RUNLOCAL_STATE_DIR="${RUNLOCAL_STATE_DIR:-$ROOT_DIR/.runlocal}"
PIDS=()
PID_FILE=""
STOPPED_PREVIOUS=0

usage() {
    cat <<'USAGE'
Usage: ./runlocal.sh [setup|services|backend|frontend|frontend-release|all|release|killall|help]

  setup             Check installed Rust and Node.js tools; install nothing
  services          Prepare the local SQLite database (imports an earlier PostgreSQL one once)
  backend           Build and run thesis-server; SQL migrations run at startup
  frontend          Run Next.js development server
  frontend-release  Build and run Next.js production server
  all               Run backend and frontend together (default)
  release           Run backend and production frontend together
  killall           Gracefully stop only processes recorded by this launcher
  help              Show this message

Configuration:
  THESIS_RUST_DATABASE_URL / THESIS_DATABASE_URL / DATABASE_URL
                     Optional SQLite file path or sqlite: URL, exported or in backend/.env
  BACKEND_PORT       Backend port (default 8000)
  FRONTEND_PORT      Frontend port (default 3000)
  THESIS_RUST_BIND    Backend socket address (default 0.0.0.0:<BACKEND_PORT>)
  RUST_PROFILE       dev or release (default dev)
  RUST_FEATURES      Cargo features (default local-embeddings; empty disables the local model)
  THESIS_PROFILE     desktop (default: every job may run at once) or phone (one at a time)
  THESIS_JOB_SLOTS   Background job runs allowed at once; overrides the profile
  CARGO_BUILD_JOBS   Cargo build concurrency
  SCOOP_DATA_DIR     Durable model/data directory (default ~/.local/share/scoop)
  SCOOP_OPERATOR     Review decision operator (default current user)
  NEXT_PUBLIC_API_URL  Browser API URL (default http://localhost:<BACKEND_PORT>)
  RUNLOCAL_STATE_DIR  Owned process records (default .runlocal)

The backend has no external services: the database is the SQLite file
SCOOP_DATA_DIR/thesis.sqlite and embeddings run inside Rust. On the first start
without that file, an earlier PostgreSQL database in SCOOP_DATA_DIR/postgres is
copied into it once with tools/pg-to-sqlite; the PostgreSQL data stays on disk.
No privileged service changes.
The Rust server loads backend/.env; exported settings take precedence.
Starting stops any earlier run recorded by this launcher, then checks that its ports are free.
USAGE
}

require_cmd() {
    command -v "$1" >/dev/null 2>&1 || {
        printf 'Required command is not installed: %s\n' "$1" >&2
        return 1
    }
}

process_start() {
    ps -p "$1" -o lstart= 2>/dev/null
}

record_process() {
    local pid="$1"
    PIDS+=("$pid")
    printf '%s|%s\n' "$pid" "$(process_start "$pid")" >> "$PID_FILE"
}

stop_recorded() {
    local file="$1" pid started current
    [[ -f "$file" ]] || return 0
    while IFS='|' read -r pid started; do
        [[ "$pid" =~ ^[0-9]+$ && -n "$started" ]] || continue
        current="$(process_start "$pid")" || continue
        if [[ "$current" == "$started" ]]; then
            kill -TERM -- "-$pid" 2>/dev/null || true
        fi
    done < "$file"
}

# Stop every earlier launcher's recorded processes and drop its record, so a new start replaces a
# run left open in another terminal instead of failing on its ports.
stop_previous_runs() {
    local file
    for file in "$RUNLOCAL_STATE_DIR"/*.pids; do
        [[ -e "$file" && "$file" != "$PID_FILE" ]] || continue
        [[ -s "$file" ]] && STOPPED_PREVIOUS=1
        stop_recorded "$file"
        rm -f -- "$file"
    done
}

port_in_use() {
    (: <"/dev/tcp/127.0.0.1/$1") 2>/dev/null
}

port_owner() {
    command -v ss >/dev/null 2>&1 || return 0
    ss -Hltnp "sport = :$1" 2>/dev/null | grep -o 'users:(([^)]*' | head -n 1 | sed 's/users:((//'
}

# Wait up to 10 s for ports a stopped run held, then fail clearly if another program holds one.
require_free_port() {
    local port="$1" name="$2" variable="$3" attempt attempts=1 owner
    (( STOPPED_PREVIOUS )) && attempts=50
    for ((attempt = 0; attempt < attempts; attempt++)); do
        port_in_use "$port" || return 0
        (( attempt + 1 < attempts )) && sleep 0.2
    done
    owner="$(port_owner "$port")"
    printf 'Port %s for the %s is in use%s. Stop that process or set %s.\n' \
        "$port" "$name" "${owner:+ by $owner}" "$variable" >&2
    return 1
}

cleanup() {
    trap - EXIT INT TERM
    if [[ -n "$PID_FILE" ]]; then
        stop_recorded "$PID_FILE"
        for pid in "${PIDS[@]}"; do
            wait "$pid" 2>/dev/null || true
        done
        rm -f -- "$PID_FILE"
    fi
}

check_database() {
    local local_url
    local_url="$(bash "$ROOT_DIR/scripts/runlocal-database")"
    if [[ -n "$local_url" ]]; then
        export THESIS_RUST_DATABASE_URL="$local_url"
    fi
}

run_backend() {
    require_cmd cargo
    require_cmd setsid
    check_database
    local args=(build --locked --manifest-path "$BACKEND_DIR/Cargo.toml" -p thesis-server)
    local profile=debug
    case "$RUST_PROFILE" in
        dev) ;;
        release) args+=(--release); profile=release ;;
        *) printf 'RUST_PROFILE must be dev or release.\n' >&2; return 1 ;;
    esac
    if [[ -n "$RUST_FEATURES" ]]; then
        args+=(--features "$RUST_FEATURES")
    fi
    cargo "${args[@]}"
    export THESIS_RUST_BIND="${THESIS_RUST_BIND:-0.0.0.0:$BACKEND_PORT}"
    export SCOOP_OPERATOR="${SCOOP_OPERATOR:-${USER:-}}"
    (cd "$BACKEND_DIR"; exec setsid "target/$profile/thesis-server") &
    record_process "$!"
}

run_frontend() {
    require_cmd npm
    require_cmd setsid
    if [[ ! -d "$FRONTEND_DIR/node_modules" ]]; then
        printf 'Frontend dependencies are missing. Run npm ci in frontend first.\n' >&2
        return 1
    fi
    export NEXT_PUBLIC_API_URL="${NEXT_PUBLIC_API_URL:-http://localhost:$BACKEND_PORT}"
    export NEXT_PUBLIC_DOCKER_API_URL="${NEXT_PUBLIC_DOCKER_API_URL:-$NEXT_PUBLIC_API_URL}"
    if [[ "$1" == release ]]; then
        npm --prefix "$FRONTEND_DIR" run build
        setsid npm --prefix "$FRONTEND_DIR" run start -- --port "$FRONTEND_PORT" &
    else
        setsid npm --prefix "$FRONTEND_DIR" run dev -- --port "$FRONTEND_PORT" &
    fi
    record_process "$!"
}

main() {
    if (( $# > 1 )); then
        usage >&2
        return 1
    fi
    local target="${1:-all}"
    case "$target" in
        help|--help|-h) usage; return ;;
        setup)
            for cmd in cargo node npm flock setsid; do require_cmd "$cmd"; done
            printf 'Required tools are installed. Run ./runlocal.sh to start the app.\n'
            return ;;
        services) check_database; return ;;
        killall)
            stop_previous_runs
            return ;;
        backend|frontend|frontend-release|all|release) ;;
        *) usage >&2; return 1 ;;
    esac
    mkdir -p "$RUNLOCAL_STATE_DIR"
    PID_FILE="$RUNLOCAL_STATE_DIR/$$.pids"
    stop_previous_runs
    case "$target" in
        backend|all|release) require_free_port "$BACKEND_PORT" backend BACKEND_PORT ;;
    esac
    case "$target" in
        frontend|frontend-release|all|release)
            require_free_port "$FRONTEND_PORT" frontend FRONTEND_PORT ;;
    esac
    : > "$PID_FILE"
    trap cleanup EXIT
    trap 'exit 130' INT
    trap 'exit 143' TERM
    case "$target" in
        backend) run_backend ;;
        frontend) run_frontend dev ;;
        frontend-release) run_frontend release ;;
        all) run_backend; run_frontend dev ;;
        release) run_backend; run_frontend release ;;
    esac
    # Exit when either owned service stops, then shut down its companion.
    wait -n "${PIDS[@]}"
}

main "$@"
