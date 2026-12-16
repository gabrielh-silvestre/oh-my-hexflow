#!/usr/bin/env bash
set -euo pipefail

if [ -z "${GITHUB_REPOSITORY:-}" ] || [ -z "${GITHUB_OUTPUT:-}" ] || [ -z "${HEAD_SHA:-}" ]; then
  echo "::error::GITHUB_REPOSITORY, GITHUB_OUTPUT and HEAD_SHA are required"
  exit 1
fi

tag_releases="$(dirname "${BASH_SOURCE[0]}")/tag-releases.py"

cargo_toml=$(git show "${HEAD_SHA}:Cargo.toml") || {
  echo "::error::failed to read Cargo.toml at ${HEAD_SHA}"
  exit 1
}

version=$(awk '/^\[/ { s = ($0 == "[workspace.package]") } s && /^version = "/ { gsub(/^version = "|"$/, ""); print; exit }' <<<"$cargo_toml")
if ! [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "::error::Cargo.toml workspace version is not semver: $version"
  exit 1
fi
tag="v${version}"

set +e
remote_out=$(git ls-remote --exit-code origin "refs/tags/${tag}" "refs/tags/${tag}^{}")
ls_ec=$?
set -e

if [ "$ls_ec" -eq 2 ]; then
  echo "nothing to publish: remote tag ${tag} does not exist"
  echo "tag=" >> "$GITHUB_OUTPUT"
  exit 0
elif [ "$ls_ec" -ne 0 ]; then
  echo "::error::tag state unknown, git ls-remote exited ${ls_ec}"
  exit 1
fi

tag_commit=$(awk -v peeled="refs/tags/${tag}^{}" -v plain="refs/tags/${tag}" '
  $2 == peeled { peeled_sha = $1 }
  $2 == plain { plain_sha = $1 }
  END {
    if (peeled_sha != "") print peeled_sha
    else if (plain_sha != "") print plain_sha
    else exit 1
  }
' <<<"$remote_out") || {
  echo "::error::tag state unknown, ls-remote succeeded but no ref line was read"
  exit 1
}

if [ "$tag_commit" != "$HEAD_SHA" ]; then
  echo "nothing to publish: tag ${tag} points to ${tag_commit}, not ${HEAD_SHA}"
  echo "tag=" >> "$GITHUB_OUTPUT"
  exit 0
fi

releases_raw=$(gh api --paginate --slurp "repos/${GITHUB_REPOSITORY}/releases") || {
  echo "::error::release state unknown, gh api releases failed"
  exit 1
}

published_ids=$(python3 "$tag_releases" "$tag" published <<<"$releases_raw") || {
  echo "::error::release state unknown, releases JSON cannot be read"
  exit 1
}

if [ -z "$published_ids" ]; then
  echo "nothing to publish: no published release for tag ${tag}"
  echo "tag=" >> "$GITHUB_OUTPUT"
  exit 0
fi

echo "publish tag=${tag}"
echo "tag=${tag}" >> "$GITHUB_OUTPUT"
