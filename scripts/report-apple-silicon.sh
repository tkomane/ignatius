#!/usr/bin/env bash
# Turns a result from the owner's Apple silicon Mac into something that is seen.
#
# The Mac tests a commit after it was merged, so no pull request shows the result. A
# failure opens one issue, and later failures are added to it. A pass closes it, if the
# commit that passed contains every one that failed.
#
# Needs gh, with GH_TOKEN able to write issues, and:
#   REPOSITORY   owner/name
#   SHA          the commit that was tested
#   STATE        success or failure
#   DESCRIPTION  what the Mac said about it
set -euo pipefail

: "${REPOSITORY:?}" "${SHA:?}" "${STATE:?}"
title="The tests fail on Apple silicon"
how="https://github.com/$REPOSITORY/blob/main/docs/operations/mac-check.md#when-it-fails"
[[ "$SHA" =~ ^[0-9a-f]{40}$ ]] || {
  echo "not a commit: $SHA" >&2
  exit 1
}
# The words come from a program under test. Keep them plain, so they cannot become a
# link, a mention or a heading.
words="$(printf '%s' "${DESCRIPTION:-}" | LC_ALL=C tr -cd 'A-Za-z0-9_:., ()-' | cut -c 1-140)"

# Only an issue that this script opened counts, whatever somebody else calls theirs.
issue="$(gh api --method GET "repos/$REPOSITORY/issues" -f state=open -f creator='github-actions[bot]' \
  -f per_page=100 --jq "[.[] | select(.title == \"$title\" and .pull_request == null)][0].number // empty")"

case "$STATE" in
  failure)
    body="$(printf 'The tests of commit %s failed on Apple silicon, twice, each time in a new virtual machine.\n\n    %s\n\nWhat to do: %s\n' "$SHA" "$words" "$how")"
    if [[ -n "$issue" ]]; then
      gh api --method POST "repos/$REPOSITORY/issues/$issue/comments" -f body="$body" --jq .html_url
    else
      gh api --method POST "repos/$REPOSITORY/issues" -f title="$title" -f body="$body" --jq .html_url
    fi
    ;;
  success)
    if [[ -z "$issue" ]]; then
      echo "Nothing is open, so there is nothing to close."
      exit 0
    fi
    # Both or nothing: with one of them missing, a commit that failed would be forgotten.
    failed="$({
      gh api "repos/$REPOSITORY/issues/$issue" --jq .body &&
        gh api --paginate "repos/$REPOSITORY/issues/$issue/comments?per_page=100" \
          --jq '.[] | select(.user.login == "github-actions[bot]") | .body'
    } | sed -n 's/^The tests of commit \([0-9a-f]\{40\}\) failed.*/\1/p' | sort -u)"
    [[ -n "$failed" ]] || {
      echo "The issue names no commit that failed, so it stays open."
      exit 0
    }
    # Every one: the owner also tests older commits, after a newer one has failed.
    for commit in $failed; do
      order="$(gh api "repos/$REPOSITORY/compare/$commit...$SHA" --jq .status)"
      if [[ "$order" != ahead && "$order" != identical ]]; then
        echo "$SHA passed, but it does not contain $commit, which failed. The issue stays open."
        exit 0
      fi
    done
    gh api --method POST "repos/$REPOSITORY/issues/$issue/comments" \
      -f body="Commit $SHA passed on Apple silicon." --jq .html_url
    gh api --method PATCH "repos/$REPOSITORY/issues/$issue" -f state=closed --jq .state
    ;;
  *) echo "Not a result: $STATE" ;;
esac
