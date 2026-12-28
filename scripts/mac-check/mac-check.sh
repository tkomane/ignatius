#!/bin/bash
# Tests each commit of main on an Apple silicon Mac that belongs to the owner.
#
# GitHub is short of Apple silicon Macs, so it tests changes on Intel ones. This
# closes the gap from the other side: the Mac asks GitHub for the newest commit,
# tests it in a throwaway virtual machine, and reports one commit status. GitHub
# never starts anything here, and code from a pull request never reaches it.
# docs/operations/mac-check.md says what that protects and what it does not.
#
#   mac-check.sh install [folder]
#                                copy these files, fetch the image, start the schedule. The
#                                virtual machines go to the folder, which can be on another disk
#   mac-check.sh check [commit]  one round: test the newest commit, or the one named
#   mac-check.sh status          what was tested last, and what is waiting
#   mac-check.sh uninstall       stop the schedule and delete everything it made
#
# The rules that a change here must keep:
#   - Only a test that failed twice, each time in a fresh machine, reports a failure.
#     No network, no disk space or a machine that does not start is not a result:
#     nothing is reported and the next round tries again.
#   - The token stays outside the virtual machine, and off every command line.
#   - `install` copies this script, so a merge cannot change what runs on the Mac.
#
# It has to run with the bash 3.2 that macOS ships.
set -euo pipefail

REPOSITORY="tkomane/ignatius"
CONTEXT="Tests on Apple silicon"
LABEL="com.github.tkomane.ignatius-mac-check"
# macOS 26 with the command line tools, as uploaded on 5 December 2026.
IMAGE="ghcr.io/cirruslabs/macos-tahoe-base@sha256:f747a1980f560701c3f91ea5559371df4d12d2ff78a4b0bf34ba2d48135bb51a"
PROCESSORS=4
MEMORY_MB=8192
FREE_GB=30
ROUND_SECONDS=600
BOOT_SECONDS="${MAC_CHECK_BOOT_SECONDS:-300}"
# The tests stop themselves after two hours. This is for a machine that hangs.
RUN_SECONDS="${MAC_CHECK_RUN_SECONDS:-9000}"
POLL_SECONDS="${MAC_CHECK_POLL_SECONDS:-5}"

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="${MAC_CHECK_HOME:-$HOME/.ignatius-mac-check}"
agent="$HOME/Library/LaunchAgents/$LABEL.plist"
machine="ignatius-$$"
export PATH="$PATH:/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin:/sbin"
# Images and machines are large, so `install` can put them on another disk. The scripts,
# answers and logs stay here, where they are when that disk is not.
storage="$root"
if [[ -s "$root/storage" ]]; then
  storage="$(cat "$root/storage")"
fi
# In a folder that `install` made or was given. While it is not there, neither is the disk.
MARK=".ignatius-mac-check"
# Its own place, so that `uninstall` can delete it whole and Tart never prunes somebody else's.
export TART_HOME="$storage/tart"
export TART_NO_AUTO_PRUNE=1

say() {
  printf '%s %s\n' "$(date '+%Y-%m-%d %H:%M:%S')" "$*"
}

fail() {
  printf 'mac-check: %s\n' "$*" >&2
  exit 1
}

# Trouble that needs the owner. A red commit would say that the code is broken. It stays
# in the log each time, and each kind is shown once a day.
notify() {
  local shown="$root/notified-$1"
  shift
  say "$1"
  [[ -z "$(find "$shown" -mmin -1440 2>/dev/null)" ]] || return 0
  touch "$shown"
  osascript -e 'on run argv' -e 'display notification (item 1 of argv) with title "Ignatius Mac check"' \
    -e 'end run' "$1" >/dev/null 2>&1 || true
}

# Tart makes a TART_HOME that is missing, on whichever disk is there. So it is asked nothing
# while this says no.
connected() {
  [[ "$storage" == "$root" || -e "$storage/$MARK" ]]
}

# On another disk macOS decides for each program. In the schedule it refuses bash and the
# tools of macOS that bash starts, without a question, and it asks the owner about Tart. So
# in a round only Tart may read that disk. Refused, it lists no images and reports no error.
tart_sees_image() {
  local images
  images="$(tart list --source oci --quiet 2>/dev/null || true)"
  [[ $'\n'"$images"$'\n' == *$'\n'"$IMAGE"$'\n'* ]]
}

is_commit() {
  [[ "$1" =~ ^[0-9a-f]{40}$ ]]
}

# ---------------------------------------------------------------- the machine

remove_machine() {
  if [[ -n "${watcher:-}" ]]; then
    pkill -P "$watcher" 2>/dev/null || true
    kill "$watcher" 2>/dev/null || true
    watcher=""
  fi
  if connected; then
    tart stop --timeout 10 "$machine" >/dev/null 2>&1 || true
  fi
  if [[ -n "${runner:-}" ]]; then
    kill "$runner" 2>/dev/null || true
    wait "$runner" 2>/dev/null || true
    runner=""
  fi
  if connected; then
    tart delete "$machine" >/dev/null 2>&1 || true
  fi
}

# A round that lost power or was killed leaves its machine behind.
remove_leftovers() {
  local name
  connected || return 0
  for name in $(tart list --source local --quiet 2>/dev/null || true); do
    case "$name" in
      ignatius-*)
        tart stop --timeout 10 "$name" >/dev/null 2>&1 || true
        tart delete "$name" >/dev/null 2>&1 || true
        ;;
    esac
  done
}

# Tests one commit in a new machine and writes everything it said to the log.
# The answer is in $answer: passed, failed, or none.
test_once() {
  local commit="$1" log="$2" deadline last
  answer="none"
  : >"$log"
  # The disk can be pulled out between the first test and the second.
  if ! connected || ! tart clone "$IMAGE" "$machine" >>"$log" 2>&1 ||
    ! tart set --cpu "$PROCESSORS" --memory "$MEMORY_MB" "$machine" >>"$log" 2>&1; then
    remove_machine
    return 0
  fi
  # Softnet keeps the machine away from this Mac and from the home network.
  tart run --no-graphics --no-audio --no-clipboard --net-softnet "$machine" >>"$log" 2>&1 </dev/null &
  runner=$!
  # From the start, because the question whether the machine is up can hang too.
  (
    sleep "$RUN_SECONDS"
    tart stop --timeout 10 "$machine" >/dev/null 2>&1
  ) >/dev/null 2>&1 &
  watcher=$!
  deadline=$((SECONDS + BOOT_SECONDS))
  until tart exec "$machine" true >/dev/null 2>&1; do
    if ((SECONDS >= deadline)) || ! kill -0 "$runner" 2>/dev/null; then
      say "the virtual machine did not start" >>"$log"
      remove_machine
      return 0
    fi
    sleep "$POLL_SECONDS"
  done
  tart exec -i "$machine" /bin/bash -s -- "https://github.com/$REPOSITORY" "$commit" \
    <"$here/guest.sh" >>"$log" 2>&1 || true
  last="$(tail -n 1 "$log")"
  case "$last" in
    "mac-check answer: passed") answer="passed" ;;
    "mac-check answer: failed") answer="failed" ;;
  esac
  remove_machine
}

# ---------------------------------------------------------------- the report

# The log comes from the virtual machine, so only plain characters leave this Mac,
# and no more than GitHub shows.
plain() {
  LC_ALL=C tr -cd 'A-Za-z0-9_:., ()-' | cut -c "1-${1}"
}

passed_tests() {
  awk '/^test result: ok\. [0-9]+ passed/ { sum += $4 } END { print sum + 0 }' "$1"
}

# What failed, by name when tests did.
failed_tests() {
  local names
  names="$(sed -n 's/^test \(.*\) \.\.\. FAILED$/\1/p' "$1" | awk '!seen[$0]++')"
  if [[ -n "$names" ]]; then
    printf '%s failed: %s' "$(printf '%s\n' "$names" | wc -l | tr -d ' ')" \
      "$(printf '%s\n' "$names" | paste -s -d ' ' -)"
  else
    printf 'Failed at: %s' "$(sed -n 's/^mac-check step: //p' "$1" | tail -n 1)"
  fi
}

# Sends an answer that was written down before. It stays unsent when that fails, and
# the next round sends it again.
send() {
  local commit="$1" answer_file="$root/answers/$1" token state words code
  state="$(sed -n 1p "$answer_file")"
  words="$(sed -n 2p "$answer_file")"
  if ! token="$(security find-generic-password -s "$LABEL" -w 2>/dev/null)"; then
    notify token "There is no GitHub token in the keychain, so the result of ${commit:0:8} waits."
    return 0
  fi
  # A fine-grained token can be limited to commit statuses of one repository.
  if [[ ! "$token" =~ ^github_pat_[A-Za-z0-9_]+$ ]]; then
    notify token "The token in the keychain is not a fine-grained one, so it was not used."
    return 0
  fi
  # Before it is sent: GitHub can take a result although its answer gets lost.
  touch "$root/last-send"
  # `-q` leaves out the settings of the user, which could print the token to the log.
  code="$(
    printf 'header = "Authorization: Bearer %s"\n' "$token" |
      curl -q --silent --show-error --max-time 60 --config - --output /dev/null --write-out '%{http_code}' \
        --header 'Accept: application/vnd.github+json' --header 'X-GitHub-Api-Version: 2022-11-28' \
        --data "$(jq -cn --arg state "$state" --arg context "$CONTEXT" --arg description "$words" \
          --arg url "https://github.com/$REPOSITORY/blob/main/docs/operations/mac-check.md" \
          '{state: $state, context: $context, description: $description, target_url: $url}')" \
        "https://api.github.com/repos/$REPOSITORY/statuses/$commit"
  )" || true
  case "$code" in
    201)
      touch "$root/sent/$commit"
      say "reported $state for $commit: $words"
      ;;
    422)
      # For good, for example because it no longer knows the commit. Later ones must not wait.
      touch "$root/sent/$commit"
      notify "$commit" "GitHub does not take the result of ${commit:0:8} (422), so only this Mac has it: $state, $words"
      ;;
    401 | 403 | 404)
      notify token "GitHub refused the token ($code), so the result of ${commit:0:8} waits. It may have expired."
      ;;
    *) say "GitHub did not take the result of $commit (${code:-no answer}). The next round sends it again." ;;
  esac
}

# Sends the oldest result that still waits, and never two within five minutes, whichever
# round they come from. Two at the same moment could each open an issue, and a pass has to
# come after the failure that it repairs.
send_waiting() {
  local name
  [[ -z "$(find "$root/last-send" -mmin -5 2>/dev/null)" ]] || return 0
  # shellcheck disable=SC2012,SC2045 # The names are commit ids.
  for name in $(ls -tr "$root/answers"); do
    is_commit "$name" && [[ -s "$root/answers/$name" ]] || continue
    if [[ ! -e "$root/sent/$name" ]]; then
      send "$name"
      return 0
    fi
  done
}

write_answer() {
  printf '%s\n%s\n' "$2" "$3" >"$root/answers/$1.new"
  # A second test of the same commit replaces its status. First the mark goes, so that
  # a round that ends here cannot leave the new answer unsent.
  rm -f "$root/sent/$1"
  mv "$root/answers/$1.new" "$root/answers/$1"
}

# ---------------------------------------------------------------- one round

newest_commit() {
  # No credential, and none of this Mac's git settings.
  GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 GIT_TERMINAL_PROMPT=0 \
    git ls-remote "https://github.com/$REPOSITORY" refs/heads/main 2>/dev/null | cut -f 1
}

# After three rounds without an answer, every six hours is enough.
may_try() {
  local tries="$root/tries/$1"
  [[ -e "$tries" ]] || return 0
  (($(wc -l <"$tries") < 3)) && return 0
  [[ -n "$(find "$tries" -mmin +360)" ]]
}

check() {
  local wanted="${1:-}" commit free log first
  mkdir -p "$root/answers" "$root/sent" "$root/tries" "$root/logs"
  # launchd never starts a second round, but somebody can by hand. The lock is a link
  # that names its round, so it never exists without a name. After a restart that number
  # can belong to another program, so the name of the program counts too. `-ww` because
  # ps cuts a long line at the width of the window, and with it that name.
  if ! ln -s "$$" "$root/lock" 2>/dev/null; then
    case "$(ps -ww -p "$(readlink "$root/lock" || echo 0)" -o command= 2>/dev/null || true)" in
      *mac-check.sh*)
        say "another round is running"
        return 0
        ;;
    esac
    rm -rf "$root/lock"
    ln -s "$$" "$root/lock"
  fi
  trap 'remove_machine; rm -rf "$root/lock"' EXIT
  trap 'exit 1' HUP INT TERM

  send_waiting

  commit="$wanted"
  if [[ -z "$commit" ]]; then
    commit="$(newest_commit || true)"
    is_commit "$commit" || {
      say "GitHub cannot be reached. The next round asks again."
      return 0
    }
    # A lost round can leave an empty file, which is not an answer.
    [[ -s "$root/answers/$commit" ]] && return 0
    may_try "$commit" || return 0
  fi
  is_commit "$commit" || fail "'$commit' is not a full commit id"

  # Like a Mac that is asleep: not a result, and not a try.
  if ! connected; then
    say "$storage is not connected. ${commit:0:8} waits."
    return 0
  fi
  if [[ "$storage" != "$root" ]] && ! tart_sees_image; then
    # Tart can wait for the owner's answer for hours, and the disk can be gone by then.
    if ! connected; then
      say "$storage is not connected. ${commit:0:8} waits."
      return 0
    fi
    notify access "Tart does not see its image in $storage, so ${commit:0:8} waits. Allow tart in System Settings, Privacy & Security, Files & Folders, Removable Volumes. If it is allowed, run install again."
    return 0
  fi

  # First, because what a lost round left behind can be what fills the disk.
  remove_leftovers
  free="$(df -g "$storage" | awk 'NR == 2 { print $4 }')"
  if ((free < FREE_GB)); then
    notify disk "Only $free GB is free, and a test needs $FREE_GB GB. ${commit:0:8} waits."
    return 0
  fi

  # Without this the Mac could fall asleep in the middle of the tests.
  caffeinate -i -w "$$" >/dev/null 2>&1 &
  log="$root/logs/$commit.log"
  say "testing $commit"
  # Counted before the test, so that a test that crashes the Mac is not repeated at once.
  date >>"$root/tries/$commit"
  test_once "$commit" "$log"
  if [[ "$answer" == failed ]]; then
    first="$(failed_tests "$log")"
    mv "$log" "$root/logs/$commit.first.log"
    say "$commit failed. Testing it again in a new machine."
    test_once "$commit" "$log"
    if [[ "$answer" == passed ]]; then
      write_answer "$commit" success \
        "$(printf 'Passed at the second try. First: %s' "$first" | plain 140)"
    fi
  elif [[ "$answer" == passed ]]; then
    write_answer "$commit" success "$(passed_tests "$log") tests passed"
  fi
  if [[ "$answer" == failed ]]; then
    write_answer "$commit" failure "$(failed_tests "$log" | plain 140)"
  fi

  find "$root/logs" -name '*.log' -mtime +30 -delete
  if [[ "$answer" == none ]]; then
    say "no answer for $commit, so nothing is reported. See $log"
    # Or more: the third round may have been cut off before it came here.
    if (($(wc -l <"$root/tries/$commit") >= 3)); then
      notify machine "${commit:0:8} could not be tested three times. The reason is in its log."
    fi
    return 0
  fi
  rm -f "$root/tries/$commit"
  # Usually this one, at once. After a time without a connection, older ones go first.
  send_waiting
}

# ---------------------------------------------------------------- the schedule

# Takes the folder for the virtual machines. It must be new, empty or ours already.
use_folder() {
  # The shell adds a slash when it completes the name.
  local folder="${1%/}" kind
  [[ "$folder" == /* && "$folder" != *$'\n'* ]] || fail "the folder needs its full path"
  [[ "$storage" == "$root" || "$storage" == "$folder" ]] ||
    fail "the machines are in $storage now. Run uninstall first"
  # Without -p: a disk that is not connected must not become a folder on this one.
  [[ -d "$folder" ]] || mkdir "$folder" || fail "is the disk of $folder connected?"
  [[ -e "$folder/$MARK" || -z "$(ls -A "$folder")" ]] || fail "$folder holds something else"
  # A new machine is a copy that shares its data with the image. Only APFS can do that.
  kind="$(diskutil info "$(df "$folder" | awk 'NR == 2 { print $1 }')" | sed -n 's/^ *Type (Bundle): *//p')" || true
  [[ "$kind" == apfs ]] || fail "$folder is not on an APFS disk"
  echo "The virtual machines of the Ignatius Mac check. mac-check.sh uninstall removes them." >"$folder/$MARK"
  printf '%s\n' "$folder" >"$root/storage"
  storage="$folder"
  export TART_HOME="$storage/tart"
}

install() {
  [[ "$(uname -s)-$(uname -m)" == Darwin-arm64 ]] || fail "this needs an Apple silicon Mac"
  local tool
  for tool in tart softnet jq; do
    command -v "$tool" >/dev/null || fail "$tool is missing. Run: brew install openai/tools/tart"
  done
  security find-generic-password -s "$LABEL" >/dev/null 2>&1 ||
    fail "there is no token yet. docs/operations/mac-check.md says how to make one"
  # Tart asks for the password once to let Softnet run. The schedule cannot answer.
  [[ -n "$(find "$(readlink -f "$(command -v softnet)")" -user root -perm -4000)" ]] ||
    fail "Softnet is not set up. docs/operations/mac-check.md has the command"
  mkdir -p "$root" "$HOME/Library/LaunchAgents"
  [[ -z "${1:-}" ]] || use_folder "$1"
  connected || fail "$storage is not connected"
  # Bash reads a script while it runs it, so a round that is running keeps its old file.
  for tool in mac-check.sh guest.sh; do
    cp "$here/$tool" "$root/$tool.new"
    chmod 755 "$root/$tool.new"
    mv "$root/$tool.new" "$root/$tool"
  done
  tart pull "$IMAGE"
  cat >"$agent" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>$LABEL</string>
  <key>ProgramArguments</key>
  <array><string>/bin/bash</string><string>$root/mac-check.sh</string><string>check</string></array>
  <key>StartInterval</key><integer>$ROUND_SECONDS</integer>
  <key>RunAtLoad</key><true/>
  <!-- Not "Background": that keeps the tests on the slow cores, and time is a limit. -->
  <key>Nice</key><integer>10</integer>
  <key>StandardOutPath</key><string>$root/mac-check.log</string>
  <key>StandardErrorPath</key><string>$root/mac-check.log</string>
</dict>
</plist>
PLIST
  launchctl bootout "gui/$(id -u)/$LABEL" 2>/dev/null || true
  # A round that is still ending keeps the old schedule for a moment.
  for tool in 1 2 3 4 5 6; do
    launchctl bootstrap "gui/$(id -u)" "$agent" 2>/dev/null && break
    [[ "$tool" != 6 ]] || fail "launchd did not take the schedule. Run install again"
    sleep "$POLL_SECONDS"
  done
  # What an earlier install kept here, before the machines went to another disk.
  if [[ "$storage" != "$root"* ]]; then
    rm -rf "$root/tart"
  fi
  say "the Mac now asks GitHub every $((ROUND_SECONDS / 60)) minutes. Log: $root/mac-check.log"
}

uninstall() {
  launchctl bootout "gui/$(id -u)/$LABEL" 2>/dev/null || true
  remove_leftovers
  rm -f "$agent"
  security delete-generic-password -s "$LABEL" >/dev/null 2>&1 || true
  if ! connected; then
    echo "Still there: $storage, because its disk is not connected. Delete that folder later."
  elif [[ "$storage" != "$root" ]]; then
    rm -rf "$storage/tart" "${storage:?}/$MARK"
    rmdir "$storage" 2>/dev/null || true
  fi
  # Also after an install that was cut off, or the next one could not choose another folder.
  rm -f "$root/storage"
  # Only a folder that this script made.
  if [[ -e "$root/mac-check.sh" ]]; then
    rm -rf "$root"
  fi
  say "removed the schedule, the images, the logs and the token on this Mac"
  echo "Still there: Tart (brew uninstall tart softnet), and the token at https://github.com/settings/personal-access-tokens"
}

status() {
  local commit file
  if launchctl print "gui/$(id -u)/$LABEL" >/dev/null 2>&1; then
    echo "schedule: on, every $((ROUND_SECONDS / 60)) minutes"
  else
    echo "schedule: off"
  fi
  echo "virtual machines: $storage$(connected || echo ', not connected')"
  commit="$(newest_commit || true)"
  if ! is_commit "$commit"; then
    echo "newest commit of main: GitHub cannot be reached"
  elif [[ -e "$root/answers/$commit" ]]; then
    echo "newest commit of main: ${commit:0:8}, tested"
  else
    echo "newest commit of main: ${commit:0:8}, waiting"
  fi
  # shellcheck disable=SC2012 # The names are commit ids.
  for file in $(ls -t "$root/answers" 2>/dev/null | head -n 5); do
    printf '%s %s: %s%s\n' "${file:0:8}" "$(sed -n 1p "$root/answers/$file")" \
      "$(sed -n 2p "$root/answers/$file")" "$([[ -e "$root/sent/$file" ]] || echo ' (not sent yet)')"
  done
}

case "${1:-}" in
  install) install "${2:-}" ;;
  check) check "${2:-}" ;;
  status) status ;;
  uninstall) uninstall ;;
  *) fail "usage: mac-check.sh install [folder] | check [commit] | status | uninstall" ;;
esac
