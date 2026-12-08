#!/usr/bin/env bash
set -euo pipefail

if [ -z "${GITHUB_REPOSITORY:-}" ] || [ -z "${GITHUB_OUTPUT:-}" ]; then
  echo "::error::GITHUB_REPOSITORY and GITHUB_OUTPUT are required"
  exit 1
fi

tag_releases="$(dirname "${BASH_SOURCE[0]}")/tag-releases.py"

version=$(awk '/^\[/ { s = ($0 == "[workspace.package]") } s && /^version = "/ { gsub(/^version = "|"$/, ""); print; exit }' Cargo.toml)
if ! [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "::error::Cargo.toml workspace version is not semver: $version"
  exit 1
fi
tag="v${version}"
commit=$(git rev-parse "HEAD^{commit}")

set +e
remote_out=$(git ls-remote --exit-code origin "refs/tags/${tag}" "refs/tags/${tag}^{}")
ls_ec=$?
set -e

if [ "$ls_ec" -eq 2 ]; then
  action=publish
elif [ "$ls_ec" -eq 0 ]; then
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
  releases_raw=$(gh api --paginate --slurp "repos/${GITHUB_REPOSITORY}/releases") || {
    echo "::error::release state unknown, gh api releases failed"
    exit 1
  }
  published_ids=$(python3 "$tag_releases" "$tag" published <<<"$releases_raw") || {
    echo "::error::release state unknown, releases JSON cannot be read"
    exit 1
  }
  if [ -n "$published_ids" ]; then
    action=none
  elif [ "$tag_commit" = "$commit" ]; then
    action=resume
  else
    echo "::error::tag ${tag} points to ${tag_commit}, this commit is ${commit}"
    exit 1
  fi
else
  echo "::error::tag state unknown, git ls-remote exited $ls_ec"
  exit 1
fi

echo "action=${action}" >> "$GITHUB_OUTPUT"
echo "version=${version}" >> "$GITHUB_OUTPUT"
echo "tag=${tag}" >> "$GITHUB_OUTPUT"
echo "commit=${commit}" >> "$GITHUB_OUTPUT"