#!/usr/bin/env bash
set -euo pipefail

changes="$(git --no-optional-locks status --porcelain --untracked-files=all --no-renames -- panel/)"
if [[ -z "${changes}" ]]; then
  exit 0
fi

expected_version="$(tr -d '[:space:]' < panel/.node-version)"

if ! command -v node >/dev/null 2>&1; then
  echo "Missing node ${expected_version}: install or activate Node ${expected_version} (see panel/.node-version)." >&2
  exit 1
fi

node_version="$(node -p 'process.versions.node')"
if [[ "${node_version}" != "${expected_version}" ]]; then
  echo "Wrong node version ${node_version} (expected ${expected_version}): activate Node ${expected_version} (see panel/.node-version)." >&2
  exit 1
fi

if ! command -v npm >/dev/null 2>&1; then
  echo "Missing npm: install Node ${expected_version} with npm (see panel/.node-version)." >&2
  exit 1
fi

if [[ ! -d panel/node_modules ]]; then
  echo "Missing panel/node_modules: run npm ci --prefix panel" >&2
  exit 1
fi

exec npm --prefix panel run check
