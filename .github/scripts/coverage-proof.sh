#!/usr/bin/env bash
set -euo pipefail

allow_empty=0
if [ "${1:-}" = "--allow-empty" ]; then
  allow_empty=1
  shift
fi

if [ "$#" -ne 2 ]; then
  echo "::error::coverage-proof: expected log path and list path (optional --allow-empty first)"
  exit 1
fi

log_file=$1
list_file=$2

if [ ! -r "$log_file" ]; then
  echo "::error::coverage-proof: cannot read log file: $log_file"
  exit 1
fi

if [ ! -r "$list_file" ]; then
  echo "::error::coverage-proof: cannot read list file: $list_file"
  exit 1
fi

listed=$(grep -c ': test$' "$list_file" || true)
read -r passed failed ignored < <(awk '/^test result:/ {
  for (i = 1; i < NF; i++) {
    if ($(i + 1) ~ /^passed/) p += $i
    if ($(i + 1) ~ /^failed/) f += $i
    if ($(i + 1) ~ /^ignored/) g += $i
  }
} END { print p + 0, f + 0, g + 0 }' "$log_file")

echo "listed=$listed passed=$passed failed=$failed ignored=$ignored"

if [ "$listed" -eq 0 ] && [ "$allow_empty" -eq 0 ]; then
  echo "::error::coverage mismatch: listed=$listed passed=$passed failed=$failed ignored=$ignored"
  exit 1
fi

if [ "$listed" -ne "$passed" ] || [ "$failed" -ne 0 ] || [ "$ignored" -ne 0 ]; then
  echo "::error::coverage mismatch: listed=$listed passed=$passed failed=$failed ignored=$ignored"
  exit 1
fi