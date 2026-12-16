#!/usr/bin/env bash
set -euo pipefail

mode="check"
if [[ $# -gt 1 ]]; then
  echo "Usage: $0 [--fix]" >&2
  exit 2
elif [[ $# -eq 1 ]]; then
  case "$1" in
    --fix) mode="fix" ;;
    *)
      echo "Unknown argument: $1 (expected --fix or no arguments)" >&2
      exit 2
      ;;
  esac
fi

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

if [[ "${mode}" == "fix" ]]; then
  npm --prefix panel run lint -- --fix
  npm --prefix panel run lint:css -- --fix
  exec npm --prefix panel run format
fi

exec npm --prefix panel run check
