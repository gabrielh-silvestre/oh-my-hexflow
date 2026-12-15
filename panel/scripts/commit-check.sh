#!/usr/bin/env bash
set -euo pipefail

changes="$(git --no-optional-locks status --porcelain --untracked-files=all --no-renames -- panel/)"
if [[ -z "${changes}" ]]; then
  exit 0
fi

expected_major="$(tr -d '[:space:]' < panel/.nvmrc)"
expected_major="${expected_major%%.*}"

if ! command -v node >/dev/null 2>&1; then
  echo "Missing node ${expected_major}: install or activate Node ${expected_major} (see panel/.nvmrc)." >&2
  exit 1
fi

node_major="$(node -p 'process.versions.node.split(".")[0]')"
if [[ "${node_major}" != "${expected_major}" ]]; then
  echo "Wrong node major ${node_major} (expected ${expected_major}): activate Node ${expected_major} (see panel/.nvmrc)." >&2
  exit 1
fi

if ! command -v npm >/dev/null 2>&1; then
  echo "Missing npm: install Node ${expected_major} with npm (see panel/.nvmrc)." >&2
  exit 1
fi

if [[ ! -d panel/node_modules ]]; then
  echo "Missing panel/node_modules: run npm ci --prefix panel" >&2
  exit 1
fi

exec npm --prefix panel run check
