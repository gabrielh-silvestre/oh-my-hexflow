#!/usr/bin/env bash
# Espera o CI do push de COMMIT_SHA; só sai 0 com ele verde.
set -uo pipefail

sha="$COMMIT_SHA"
deadline=$((SECONDS + 1800))
fail() { echo "::error::ci gate for $sha: $1"; exit 1; }
while :; do
  runs=$(timeout 60 gh run list --repo "$GITHUB_REPOSITORY" --workflow ci --event push --commit "$sha" --limit 50 --json databaseId,createdAt,status,conclusion) \
    || fail "ci state unknown, the gh call failed (auth, rate limit, network or server error)"
  state=$(jq -r 'if type != "array" then error("not a list")
    elif length == 0 then "missing"
    else sort_by(.createdAt) | last | "\(.status) \(.conclusion // "")" end' <<<"$runs") \
    || fail "ci state unknown, gh returned JSON that cannot be read"
  case "$state" in
    "completed success")
      echo "ci is green on $sha"; exit 0 ;;
    completed*)
      fail "ci state: $state" ;;
  esac
  if [ "$SECONDS" -ge "$deadline" ]; then
    [ "$state" = missing ] && fail "no push run of ci on this commit after 30 minutes (ci state: missing); the likely cause is that the commit was never pushed to its branch"
    fail "ci still not finished after 30 minutes (ci state: $state)"
  fi
  echo "ci on $sha is $state; waiting"
  sleep 30
done
