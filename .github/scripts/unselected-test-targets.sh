#!/usr/bin/env bash
set -euo pipefail

metadata=$(cargo metadata --no-deps --format-version 1 --locked) || {
  echo "::error::unselected-test-targets: cargo metadata failed"
  exit 1
}

unselected=$(python3 -c '
import json
import sys

data = json.load(sys.stdin)
for pkg in data.get("packages", []):
    pkg_name = pkg["name"]
    for target in pkg.get("targets", []):
        if not target.get("test"):
            continue
        kinds = target.get("kind", [])
        name = target.get("name") or "(default)"
        kind_str = ",".join(kinds)
        if "lib" in kinds or "bin" in kinds:
            continue
        if "test" in kinds and name == "integration":
            continue
        if "test" in kinds and name == "e2e" and pkg_name == "omhl":
            continue
        print(f"{pkg_name} {name} {kind_str}")
' <<<"$metadata") || {
  echo "::error::unselected-test-targets: python3 failed"
  exit 1
}

if [ -n "$unselected" ]; then
  while IFS= read -r line; do
    echo "::error::unselected test target not covered by ci jobs: $line"
  done <<<"$unselected"
  exit 1
fi