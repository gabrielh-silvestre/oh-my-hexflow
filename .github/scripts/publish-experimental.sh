#!/usr/bin/env bash
# Troca a pré-release `experimental` pelos arquivos da pasta dada.
# Uso: publish-experimental.sh <pasta> <versão> <commit>
set -euo pipefail

dist=$1 version=$2 commit=$3
tag=experimental
notes="Experimental build of develop at ${commit}. It may change or break; see docs/experimental-install.md."

releases=$(gh release list --limit 200 --json tagName --jq '.[].tagName')
if grep -qx "$tag" <<<"$releases"; then
  gh api --silent -X PATCH "repos/${GH_REPO}/git/refs/tags/${tag}" -f sha="$commit" -F force=true
  gh release upload "$tag" "$dist"/* --clobber
  gh release edit "$tag" --prerelease --title "omhl ${version}" --notes "$notes"
else
  gh release create "$tag" "$dist"/* --prerelease --target "$commit" --title "omhl ${version}" --notes "$notes"
fi
