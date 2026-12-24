#!/usr/bin/env bash
# Reports the result of the macOS tests, and asks for another Mac when GitHub
# never provided one.
#
# GitHub cancels a macOS job that waited 15 minutes without a machine. That says
# nothing about the code, so it is not a result. This script passes only when the
# tests passed on a Mac and fails when they failed on one. While no Mac has been
# given out it asks again, and past its limit it fails and says nothing was tested.
#
# Needs gh, with GH_TOKEN able to re-run jobs, and:
#   REPOSITORY  owner/name
#   HEAD_SHA    the commit under test
#   HEAD_BRANCH the branch or tag it is on
#   EVENT_NAME  the event that started both workflows
set -euo pipefail

: "${REPOSITORY:?}" "${HEAD_SHA:?}" "${HEAD_BRANCH:?}" "${EVENT_NAME:?}"
poll_seconds="${POLL_SECONDS:-60}"
limit_seconds="${LIMIT_SECONDS:-19800}"
summary="${GITHUB_STEP_SUMMARY:-/dev/null}"
refused=0

finish() {
  echo "$2" | tee -a "$summary"
  exit "$1"
}

while ((SECONDS < limit_seconds)); do
  # A failed request is not a result either. The next round asks again.
  run="$(gh api --method GET "repos/$REPOSITORY/actions/workflows/macos.yml/runs" \
    -f head_sha="$HEAD_SHA" -f event="$EVENT_NAME" -f branch="$HEAD_BRANCH" -f per_page=1 \
    --jq '.workflow_runs[0] // empty | "\(.id) \(.status) \(.conclusion) \(.run_attempt)"' || true)"
  read -r id status conclusion attempt <<<"$run" || true
  if [[ "${status:-}" != completed ]]; then
    sleep "$poll_seconds"
    continue
  fi
  url="https://github.com/$REPOSITORY/actions/runs/$id"
  if [[ "$conclusion" == success ]]; then
    finish 0 "The tests passed on macOS, on attempt $attempt: $url"
  fi

  job="$(gh api "repos/$REPOSITORY/actions/runs/$id/jobs" \
    --jq '.jobs[0] // empty | "\(.id) \(.conclusion) \(.runner_id // 0) \(.steps | length)"' || true)"
  read -r job_id job_conclusion runner steps <<<"$job" || true
  # Between a request to re-run and its start, the job has no conclusion yet.
  if [[ -z "${job_id:-}" || "$job_conclusion" == null ]]; then
    sleep "$poll_seconds"
    continue
  fi
  if [[ "$job_conclusion" != cancelled || "$runner" != 0 || "$steps" != 0 ]]; then
    finish 1 "The macOS tests did not pass (${job_conclusion}): $url"
  fi
  # A newer push also cancels a job before it starts. Running that one again would
  # cancel the newer one, so GitHub has to say that it found no machine.
  why="$(gh api "repos/$REPOSITORY/check-runs/$job_id/annotations" --jq '.[].message' || true)"
  if [[ "$conclusion" != failure && "$why" != *"not acquired by Runner"* ]]; then
    finish 1 "The macOS tests were cancelled before they started: $url"
  fi

  echo "GitHub had no Mac for attempt $attempt. Asking for another."
  if gh api --method POST "repos/$REPOSITORY/actions/runs/$id/rerun-failed-jobs" >/dev/null; then
    refused=0
  elif ((++refused == 5)); then
    finish 1 "GitHub had no Mac, and refused to try again. Nothing was tested. Re-run it by hand: $url"
  fi
  sleep "$poll_seconds"
done
finish 1 "GitHub provided no Mac within $((limit_seconds / 60)) minutes. Nothing was tested on macOS."
