#!/usr/bin/env bash
set -euo pipefail

if [ -z "${GITHUB_REPOSITORY:-}" ]; then
  echo "::error::GITHUB_REPOSITORY is required"
  exit 1
fi

tag="${1:-}"
if [ -z "$tag" ]; then
  echo "::error::tag argument is required"
  exit 1
fi

tag_releases="$(dirname "${BASH_SOURCE[0]}")/tag-releases.py"

releases_raw=$(gh api --paginate --slurp "repos/${GITHUB_REPOSITORY}/releases") || {
  echo "::error::cannot list releases to remove drafts"
  exit 1
}

ids_text=$(python3 "$tag_releases" "$tag" draft <<<"$releases_raw") || {
  echo "::error::releases JSON cannot be read"
  exit 1
}

if [ -z "$ids_text" ]; then
  exit 0
fi

while IFS= read -r id; do
  [ -z "$id" ] && continue
  gh api -X DELETE "repos/${GITHUB_REPOSITORY}/releases/${id}" || {
    echo "::error::failed to delete draft release ${id}"
    exit 1
  }
done <<<"$ids_text"