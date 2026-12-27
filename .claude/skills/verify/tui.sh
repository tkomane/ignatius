#!/usr/bin/env bash
# Drives the real Ignatius workbench in a tmux terminal, so that a change can be
# looked at where nobody has a screen. Synthetic fixtures only.
#
#   tui.sh up                     start a disposable PostgreSQL (Docker, else a local one)
#   tui.sh uri                    print the synthetic connection URI of that server
#   tui.sh open [COLSxROWS] [..]  start the workbench; the rest goes to `ignatius connect`
#   tui.sh type 'SELECT 1'        type literal text
#   tui.sh key C-r Escape         press keys, in tmux names
#   tui.sh size 80x24             resize the terminal
#   tui.sh wait 'regex' [secs]    wait until the screen shows it, or fail (default 10)
#   tui.sh absent 'regex'         fail if the screen shows it
#   tui.sh shot NAME              save the screen to target/verify/NAME.txt and print it
#   tui.sh close                  quit, then prove exit code 0 and a restored terminal
#   tui.sh down                   stop what `up` started
set -euo pipefail

root="$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)"
cd "$root"
port="${IGNATIUS_DEV_PORT:-55432}"
session="ignatius-verify-$port"
out="$root/target/verify"
state="$out/state-$port"
binary="${IGNATIUS_BIN:-$root/target/debug/ignatius}"
mkdir -p "$out"

fail() { echo "tui.sh: $*" >&2; exit 1; }
tm() { tmux -L "$session" "$@"; }
screen() { tm capture-pane -p -t "$session"; }
# shellcheck disable=SC1091
. docker/dev.env
uri="postgres://$POSTGRES_USER:$POSTGRES_PASSWORD@127.0.0.1:$port/$POSTGRES_DB"

local_postgres() {
  local bin data socket
  bin="$(ls -d /usr/lib/postgresql/*/bin 2>/dev/null | sort -V | tail -1)"
  [[ -n "$bin" ]] || fail "no Docker and no local PostgreSQL: the database checks are SKIPPED"
  data="$(mktemp -d /tmp/ignatius-verify-pg.XXXXXX)"
  socket="$data/socket"
  mkdir "$socket"
  printf '%s' "$POSTGRES_PASSWORD" > "$data/password"
  local as=()
  if [[ "$(id -u)" == 0 ]]; then chown -R postgres "$data"; as=(setpriv --reuid=postgres --regid=postgres --clear-groups); fi
  (cd "$data"
   "${as[@]}" "$bin/initdb" -D "$data/db" -U "$POSTGRES_USER" --pwfile="$data/password" \
     --auth=scram-sha-256 -E UTF8 --locale=C.UTF-8 >/dev/null
   "${as[@]}" "$bin/pg_ctl" -D "$data/db" -w -l "$data/log" \
     -o "-p $port -c listen_addresses=127.0.0.1 -c unix_socket_directories=$socket" start >/dev/null)
  printf 'local %s %s\n' "$bin" "$data" > "$state"
  export PGPASSWORD="$POSTGRES_PASSWORD"
  local psql=(psql -qX -v ON_ERROR_STOP=1 -h 127.0.0.1 -p "$port" -U "$POSTGRES_USER")
  "${psql[@]}" -d postgres -c "CREATE DATABASE $POSTGRES_DB"
  for file in docker/init/*.sql; do "${psql[@]}" -d "$POSTGRES_DB" -f "$file"; done
  echo "Local $("$bin/postgres" --version) on port $port. No TLS server: report TLS as a SKIP."
}

case "${1:-}" in
  up)
    if (exec 3<>"/dev/tcp/127.0.0.1/$port") 2>/dev/null; then
      # Another checkout may own it, so `down` must not take it away.
      [[ -f "$state" ]] || echo shared > "$state"
      echo "A server already listens on port $port. Using it, and \`down\` leaves it running."
      echo "For one of your own, set IGNATIUS_DEV_PORT for every command."
    elif docker info >/dev/null 2>&1 && cargo --locked xtask db up; then
      echo docker > "$state"
    else
      echo "Docker cannot start the fixtures here. Trying a local PostgreSQL."
      local_postgres
    fi ;;
  uri) echo "$uri" ;;
  down)
    [[ -f "$state" ]] || fail "nothing that this script started is running"
    read -r kind bin data < "$state" || true
    if [[ "$kind" == shared ]]; then echo "Left the server on port $port running: this script did not start it."
    elif [[ "$kind" == docker ]]; then cargo --locked xtask db down
    else
      as=(); [[ "$(id -u)" == 0 ]] && as=(setpriv --reuid=postgres --regid=postgres --clear-groups)
      (cd "$data" && "${as[@]}" "$bin/pg_ctl" -D "$data/db" -m fast -w stop >/dev/null)
      case "$data" in /tmp/ignatius-verify-pg.*) rm -rf "$data" ;; esac
    fi
    rm -f "$state" ;;
  open)
    shift
    size=120x32
    if [[ "${1:-}" =~ ^[0-9]+x[0-9]+$ ]]; then size="$1"; shift; fi
    [[ -x "$binary" ]] || fail "build first: cargo build --locked --workspace --all-features"
    tm kill-server 2>/dev/null || true
    config="$(mktemp -d "$out/config.XXXXXX")"
    # A file, so that the command line on the screen cannot satisfy a `wait`.
    {
      printf 'stty -g > %q\n' "$out/stty-before"
      printf '%q --no-setup connect --config-dir %q' "$binary" "$config"
      if (( $# )); then printf ' %q' "$@"; fi
      printf ' "$VERIFY_URI"\necho "exit=$?"\nstty -g > %q\n' "$out/stty-after"
    } > "$out/run-$port.sh"
    # The shell stays behind the client, so `close` can see what the client left.
    tm -f /dev/null new-session -d -s "$session" -x "${size%x*}" -y "${size#*x}" \
      -e "VERIFY_URI=$uri" "env PS1='> ' bash --norc --noprofile"
    tm set-option -g status off
    tm set-option -g default-terminal tmux-256color
    tm send-keys -t "$session" ". '$out/run-$port.sh'" Enter ;;
  size) tm resize-window -t "$session" -x "${2%x*}" -y "${2#*x}" ;;
  type) tm send-keys -t "$session" -l -- "$2" ;;
  key) shift; for key in "$@"; do tm send-keys -t "$session" "$key"; sleep 0.15; done ;;
  wait)
    for _ in $(seq 1 $(( ${3:-10} * 5 ))); do
      if screen | grep -qE -- "$2"; then exit 0; fi
      sleep 0.2
    done
    screen >&2
    fail "the screen never showed: $2" ;;
  absent) if screen | grep -qE -- "$2"; then screen >&2; fail "the screen shows: $2"; fi ;;
  shot)
    screen > "$out/$2.txt"
    tm capture-pane -p -e -t "$session" > "$out/$2.ansi"
    cat "$out/$2.txt" ;;
  close)
    tm send-keys -t "$session" C-q
    for _ in $(seq 1 50); do screen | grep -qE '^exit=[0-9]+' && break; sleep 0.2; done
    screen | grep -qE '^exit=0$' || { screen >&2; fail "the client did not quit with exit code 0"; }
    sleep 0.3
    [[ "$(tm display-message -p -t "$session" '#{alternate_on}')" == 0 ]] || fail "still on the alternate screen"
    cmp -s "$out/stty-before" "$out/stty-after" || fail "terminal modes were not restored"
    tm kill-server
    echo "Quit with exit code 0. Alternate screen left, terminal modes restored." ;;
  *) sed -n '2,17p' "${BASH_SOURCE[0]}"; exit 2 ;;
esac
