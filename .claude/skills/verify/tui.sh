#!/usr/bin/env bash
# Drives the real Ignatius workbench in a tmux terminal of its own, so that a change can
# be looked at where nobody has a screen. Synthetic fixtures only.
#
#   tui.sh up                     start a disposable PostgreSQL (Docker, else a local one)
#   tui.sh uri                    print the synthetic connection URI of that server
#   tui.sh open [COLSxROWS] [..]  start the workbench; the rest goes to `ignatius connect`
#   tui.sh type 'SELECT 1'        type literal text
#   tui.sh key C-r Escape         press keys, in tmux names
#   tui.sh size 80x24             resize the terminal
#   tui.sh wait 'regex' [secs]    wait until the screen shows it, or fail (default 10)
#   tui.sh absent 'regex'         fail if the screen shows it, or if there is no screen
#   tui.sh shot NAME              save the screen to target/verify/NAME.txt and print it
#   tui.sh close                  quit, then prove exit code 0 and a restored terminal
#   tui.sh down                   close the workbench and stop the server that `up` started
#
# Set IGNATIUS_DEV_PORT for every command to use a server of your own. IGNATIUS_BIN names
# another client to open.
set -euo pipefail

caller="$PWD"
root="$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)"
cd "$root"
port="${IGNATIUS_DEV_PORT:-55432}"
out="$root/target/verify"
state="$out/state-$port"
exited="$out/exit-$port"
# Checkouts can share a server. They must not share a terminal.
session="ignatius-verify-$port-$(printf '%s' "$root" | cksum | cut -d' ' -f1)"
mkdir -p "$out"

# The connection settings of whoever runs this must not reach the client or psql.
for name in ${!PG*}; do unset "$name"; done
unset IGNATIUS_LOG
# Without UTF-8 the client draws its ASCII fallback, which is not what people see.
[[ "$(locale charmap 2>/dev/null)" == UTF-8 ]] || export LC_ALL=C.UTF-8
# shellcheck disable=SC1091
. docker/dev.env
uri="postgres://$POSTGRES_USER:$POSTGRES_PASSWORD@127.0.0.1:$port/$POSTGRES_DB"

fail() { echo "tui.sh: $*" >&2; exit 1; }
usage() { awk 'NR > 1 { if (!/^#/) exit; sub(/^# ?/, ""); print }' "${BASH_SOURCE[0]}"; exit 2; }
needs() { [[ -n "$1" ]] || fail "$2"; }

# ---------------------------------------------------------------------------- server

listening() { (exec 3<>"/dev/tcp/127.0.0.1/$port") 2>/dev/null; }

container() { docker ps --quiet --no-trunc --filter "publish=$port" 2>/dev/null || true; }

as_postgres() {
  if [[ "$(id -u)" == 0 ]]; then
    setpriv --reuid=postgres --regid=postgres --clear-groups "$@"
  else
    "$@"
  fi
}

# Whether the server that this checkout started is the one that runs now.
ours_runs() {
  case "$kind" in
    docker) [[ -n "$id" && "$(container)" == "$id" ]] ;;
    # A killed server can keep its process number for a while, but not its port.
    local) listening && (cd / && as_postgres "$id/pg_ctl" -D "$data/db" status >/dev/null 2>&1) ;;
    *) return 1 ;;
  esac
}

remove_data() {
  # Only a folder that mktemp made for this script.
  case "$1" in
    */../* | *[!A-Za-z0-9./_-]*) ;;
    /tmp/ignatius-verify-pg.*) rm -rf -- "$1" ;;
  esac
}

# A start that did not get to its end, for whatever reason, leaves nothing behind. It must
# not touch the note of another start that did.
unfinished="" bin=""
discard_unfinished() {
  [[ -n "$unfinished" ]] || return 0
  [[ ! -s "$unfinished/log" ]] || tail -n 20 "$unfinished/log" >&2
  (cd / && as_postgres "$bin/pg_ctl" -D "$unfinished/db" -m immediate -w stop) >/dev/null 2>&1 || true
  remove_data "$unfinished"
}
trap discard_unfinished EXIT
trap 'exit 130' INT TERM HUP

local_postgres() {
  local found data
  for found in /usr/lib/postgresql/*/bin; do
    [[ ! -x "$found/initdb" ]] || bin="$found"
  done
  [[ -n "$bin" ]] || fail "no Docker, and no PostgreSQL in /usr/lib/postgresql. \
Every check that needs a database is a SKIP, not a pass."
  data="$(mktemp -d /tmp/ignatius-verify-pg.XXXXXX)"
  unfinished="$data"
  mkdir "$data/socket"
  printf '%s' "$POSTGRES_PASSWORD" > "$data/password"
  [[ "$(id -u)" != 0 ]] || chown -R postgres "$data"
  (cd "$data" && as_postgres "$bin/initdb" -D "$data/db" -U "$POSTGRES_USER" \
    --pwfile="$data/password" --auth=scram-sha-256 -E UTF8 --locale=C.UTF-8 >/dev/null) ||
    fail "initdb failed"
  # UTC, like the Docker fixtures. initdb would take the time zone of the machine.
  (cd "$data" && as_postgres "$bin/pg_ctl" -D "$data/db" -w -l "$data/log" -o "-p $port \
-c listen_addresses=127.0.0.1 -c unix_socket_directories=$data/socket \
-c timezone=UTC -c log_timezone=UTC" start >/dev/null) ||
    fail "the local PostgreSQL did not start. If another \`up\` took port $port, run \`up\` again."
  local psql=("$bin/psql" -qX -v ON_ERROR_STOP=1 -h 127.0.0.1 -p "$port" -U "$POSTGRES_USER")
  export PGPASSWORD="$POSTGRES_PASSWORD"
  "${psql[@]}" -d postgres -c "CREATE DATABASE $POSTGRES_DB" || fail "the database was not created"
  for found in docker/init/*.sql; do
    "${psql[@]}" -d "$POSTGRES_DB" -f "$found" || fail "$found did not load, so the server is stopped again"
  done
  unset PGPASSWORD
  # Last, because it says that the server is ready and whose it is.
  printf 'local\n%s\n%s\n' "$bin" "$data" > "$state"
  unfinished=""
  echo "Started a local $("$bin/postgres" --version) on port $port. No TLS server: report TLS as a SKIP."
}

read_state() {
  kind="" id="" data=""
  [[ ! -f "$state" ]] || { read -r kind; read -r id || true; read -r data || true; } < "$state"
}

up() {
  read_state
  if ours_runs; then
    echo "The $kind server that this checkout started already runs on port $port. \`down\` stops it."
    return
  fi
  if [[ -n "$kind" ]]; then
    # What it names is gone or was replaced.
    [[ "$kind" != local ]] || remove_data "$data"
    rm -f "$state"
  fi
  if listening; then
    # Another `up` in this checkout may have finished since, and then its note stands.
    (set -o noclobber; echo shared > "$state") 2>/dev/null || true
    echo "A server that this checkout did not start listens on port $port. Using it as it is:"
    echo "its version and TLS are unknown here, and \`down\` leaves it running."
    echo "For one of your own, set IGNATIUS_DEV_PORT for every command."
  elif docker info >/dev/null 2>&1 && cargo --locked xtask db up; then
    printf 'docker\n%s\n' "$(container)" > "$state"
    echo "Started the Docker fixtures on port $port, with TLS on the next port."
  else
    echo "Docker cannot start the fixtures here. Trying a local PostgreSQL."
    local_postgres
  fi
}

down() {
  stop_terminal
  read_state
  [[ -n "$kind" ]] || fail "nothing that this script started is running"
  if ours_runs; then
    if [[ "$kind" == docker ]]; then
      cargo --locked xtask db down
    else
      (cd / && as_postgres "$id/pg_ctl" -D "$data/db" -m fast -w stop >/dev/null) ||
        ! listening || fail "the local server on port $port did not stop. Its data is in $data."
      echo "Stopped the local server on port $port."
    fi
  elif listening; then
    echo "Left the server on port $port running: this checkout did not start it."
  else
    echo "The server on port $port was already gone."
  fi
  [[ "$kind" != local ]] || remove_data "$data"
  rm -f "$state"
}

# -------------------------------------------------------------------------- terminal

tm() { tmux -L "$session" "$@"; }

stop_terminal() {
  tm kill-server 2>/dev/null || return 0
  # It answers for a moment longer. A new one that starts then is lost with it.
  for _ in $(seq 1 100); do
    tm has-session 2>/dev/null || return 0
    sleep 0.05
  done
}

need_screen() {
  tm has-session -t "$session" 2>/dev/null ||
    fail "no workbench is open in this checkout. Run \`tui.sh open\` first."
}

need_client() {
  need_screen
  [[ ! -s "$exited" ]] || { screen >&2; fail "the client has quit with exit code $(< "$exited")"; }
}

screen() { tm capture-pane -p -t "$session"; }

# Whether the screen shows a pattern. A broken pattern is a failure, not a "no".
shows() {
  local now result=0
  now="$(screen)" || fail "the screen cannot be read"
  grep -qE -- "$1" <<< "$now" || result=$?
  (( result < 2 )) || fail "not a pattern: $1"
  return "$result"
}

parse_size() {
  [[ "$1" =~ ^([0-9]+)x([0-9]+)$ ]] || fail "not a size like 80x24: $1"
  columns="${BASH_REMATCH[1]}" rows="${BASH_REMATCH[2]}"
}

open_client() {
  local size=120x32 binary config runner started=no
  if [[ "${1:-}" =~ ^[0-9]+x[0-9]+$ ]]; then size="$1"; shift; fi
  parse_size "$size"
  command -v tmux >/dev/null || fail "tmux is not installed: the terminal checks are a SKIP, not a pass"
  binary="${IGNATIUS_BIN:-$root/target/debug/ignatius}"
  [[ "$binary" == /* ]] || binary="$caller/$binary"
  [[ -x "$binary" ]] || fail "build first: cargo build --locked --workspace --all-features"
  stop_terminal
  # A client that was just stopped may still write to its own. The next `open` gets it.
  rm -rf "$out/config-$port."* 2>/dev/null || true
  rm -f "$exited"
  config="$(mktemp -d "$out/config-$port.XXXXXX")"
  runner="$out/run-$port.sh"
  # A file and not an interactive shell: one of those would write to the history of
  # whoever runs this, and its command line could satisfy a `wait`.
  {
    printf 'cd %q || exit\nstty -g > %q\n' "$caller" "$out/stty-before-$port"
    printf '%q --no-setup connect --config-dir %q' "$binary" "$config"
    if (( $# )); then printf ' %q' "$@"; fi
    printf ' %q\ncode=$?\nstty -g > %q\n' "$uri" "$out/stty-after-$port"
    # Written last, so whoever sees it can read the rest. The terminal stays for `close`.
    # shellcheck disable=SC2016
    printf 'rm -rf %q\necho "$code" > %q\nexec sleep 86400\n' "$config" "$exited"
  } > "$runner"
  for _ in 1 2 3; do
    if tm -f /dev/null -u start-server \; set-option -g default-terminal tmux-256color \; \
      set-option -g status off \; \
      new-session -d -s "$session" -x "$columns" -y "$rows" bash "$runner"; then
      started=yes
      break
    fi
    sleep 0.3
  done
  [[ "$started" == yes ]] || fail "tmux did not start"
}

type_text() {
  # tmux takes a semicolon at the end of an argument as the end of its own command.
  local text="$1" ends=0
  while [[ "$text" == *';' ]]; do text="${text%;}"; ends=$((ends + 1)); done
  [[ -z "$text" ]] || tm send-keys -t "$session" -l -- "$text"
  while (( ends > 0 )); do tm send-keys -t "$session" -l -- '\;'; ends=$((ends - 1)); done
}

wait_for() {
  local pattern="$1" seconds="${2:-10}"
  [[ "$seconds" =~ ^[0-9]+$ ]] || fail "not a number of seconds: $seconds"
  for _ in $(seq 0 $(( 10#$seconds * 5 ))); do
    if shows "$pattern"; then return; fi
    if [[ -s "$exited" ]]; then
      # What it drew last may have arrived since.
      sleep 0.2
      if shows "$pattern"; then return; fi
      need_client
    fi
    sleep 0.2
  done
  screen >&2
  fail "the screen never showed: $pattern"
}

# What the client left different, or nothing.
left_behind() {
  local flags
  flags="$(tm display-message -p -t "$session" '#{alternate_on} #{cursor_flag} #{mouse_any_flag}')"
  case "$flags" in
    "0 1 0") cmp -s "$out/stty-before-$port" "$out/stty-after-$port" || echo "the input modes changed" ;;
    1*) echo "still on the alternate screen" ;;
    "0 0"*) echo "the cursor is still hidden" ;;
    *) echo "the mouse is still captured" ;;
  esac
}

close_client() {
  local code fault=""
  need_screen
  [[ -s "$exited" ]] || tm send-keys -t "$session" C-q
  local answered=""
  for _ in $(seq 1 100); do
    [[ ! -s "$exited" ]] || break
    # SQL that never ran is asked about once. The next quit leaves.
    if [[ -z "$answered" ]] && screen | grep -q 'not saved. Leaving'; then
      tm send-keys -t "$session" C-q
      answered=1
    fi
    sleep 0.1
  done
  if [[ ! -s "$exited" ]]; then
    fault="the client did not quit on Ctrl+Q within 10 seconds. With --plain, type '\\q' and Enter first."
  else
    code="$(< "$exited")"
    [[ "$code" == 0 ]] || fault="the client quit with exit code $code"
  fi
  if [[ -z "$fault" ]]; then
    # tmux may still be reading what the client wrote last.
    for _ in $(seq 1 10); do
      fault="$(left_behind)"
      [[ -n "$fault" ]] || break
      sleep 0.2
    done
  fi
  [[ -z "$fault" ]] || screen >&2
  stop_terminal
  [[ -z "$fault" ]] || fail "$fault"
  echo "Quit with exit code 0. Alternate screen, cursor, mouse and input modes are restored."
}

case "${1:-}" in
  up) up ;;
  uri) echo "$uri" ;;
  open) shift; open_client "$@" ;;
  type)
    needs "${2:-}" "type what?"
    need_client
    type_text "$2" ;;
  key)
    needs "${2:-}" "press which key?"
    need_client
    shift
    for key in "$@"; do
      # tmux types a name that it does not know as text.
      [[ "$key" =~ ^([CMS]-)*(.|Enter|Escape|Tab|BTab|Space|BSpace|Up|Down|Left|Right|Home|End|PageUp|PageDown|IC|DC|F[0-9]+)$ ]] ||
        fail "not a key name of tmux: $key"
    done
    for key in "$@"; do
      [[ "$key" != ';' ]] || key='\;'
      tm send-keys -t "$session" "$key"
      sleep 0.15
    done ;;
  size)
    parse_size "${2:-}"
    need_client
    tm resize-window -t "$session" -x "$columns" -y "$rows" ;;
  wait)
    needs "${2:-}" "wait for what?"
    need_screen
    wait_for "$2" "${3:-10}" ;;
  absent)
    needs "${2:-}" "what must be absent?"
    need_client
    if shows "$2"; then screen >&2; fail "the screen shows: $2"; fi ;;
  shot)
    [[ "${2:-}" =~ ^[A-Za-z0-9._-]+$ ]] || fail "name the screen with letters, digits, '.', '_' or '-'"
    need_screen
    screen > "$out/$2.txt"
    tm capture-pane -p -e -t "$session" > "$out/$2.ansi"
    cat "$out/$2.txt" ;;
  close) close_client ;;
  down) down ;;
  *) usage ;;
esac
