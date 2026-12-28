#!/usr/bin/env bash
# Reads what `cargo test -- --show-output` says, passes it on, and fails when a test
# skipped. A test that finds no server says "skipping" and returns, and cargo counts
# it as passed. A job that has the servers must not take that for an answer.
#
# usage: cargo test ... -- --show-output 2>&1 | scripts/refuse-skipped-tests.sh [ALLOWED]
#
# ALLOWED is an extended regular expression for the skips that the job cannot avoid.
set -euo pipefail
# A test may print bytes that are no text.
export LC_ALL=C

# An expression that is broken or matches an empty line would allow every skip.
if [[ -n "${1:-}" ]]; then
  status=0
  grep -qE -- "$1" <<< "" || status=$?
  if [[ "$status" -ne 1 ]]; then
    echo "This expression does not say which skips to allow: $1" >&2
    exit 1
  fi
fi

log="$(mktemp)"
trap 'rm -f "$log"' EXIT
tee "$log"

if ! grep -aq '^successes:$' "$log"; then
  echo "This is not the output of passing tests. Give cargo test '-- --show-output'." >&2
  exit 1
fi

# Anywhere on the line, also after a colour. A test with the word in its name is not meant.
before="(^|[^[:alnum:]_]|"$'\033'"\[[0-9;]*m)"
skips="$(grep -aiE "${before}skipp(ing|ed)([^[:alnum:]_]|\$)" "$log" | sort | uniq -c || true)"
if [[ -z "$skips" ]]; then
  echo "No test skipped."
  exit 0
fi
refused="$skips"
if [[ -n "${1:-}" ]]; then
  refused="$(grep -aEv -- "$1" <<< "$skips" || true)"
  echo "Skips that this job allows:"
  grep -aE -- "$1" <<< "$skips" || echo "   none"
fi
if [[ -n "$refused" ]]; then
  echo "These tests skipped, and cargo counted them as passed:" >&2
  printf '%s\n' "$refused" >&2
  exit 1
fi
