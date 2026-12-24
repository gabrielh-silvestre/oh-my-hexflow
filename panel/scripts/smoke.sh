#!/usr/bin/env bash
set -euo pipefail

if [ "$#" -ne 1 ] || [ ! -x "$1" ]; then
  echo "usage: $0 <executable>" >&2
  exit 1
fi

src_exe="$1"
repo_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
schema_sql="${repo_root}/crates/hexcore/src/store/sqlite/schema.sql"
if [ ! -f "$schema_sql" ]; then
  echo "missing schema file: ${schema_sql}" >&2
  exit 1
fi

work_dir=$(mktemp -d)
tmp_dir="${work_dir}/smoke"
mkdir "$tmp_dir"
exe_pid=""

cleanup() {
  if [ -n "$exe_pid" ]; then
    kill -TERM "$exe_pid" 2>/dev/null || true
    wait "$exe_pid" 2>/dev/null || true
  fi
  (cd "$work_dir" && rm -r ./smoke) && rmdir "$work_dir"
}
trap cleanup EXIT

exe="${tmp_dir}/omhl-panel"
cp "$src_exe" "$exe"
chmod +x "$exe"

empty_dir="${tmp_dir}/empty"
mkdir -p "$empty_dir"
set +e
marker_err=$(env -i HOME="$tmp_dir" PATH=/nonexistent "$exe" --project-dir "$empty_dir" 2>&1)
marker_rc=$?
set -e
if [ "$marker_rc" -ne 1 ] || ! grep -q 'missing-marker' <<<"$marker_err"; then
  echo "expected missing-marker exit 1, got rc=${marker_rc}: ${marker_err}" >&2
  exit 1
fi

proj_dir="${tmp_dir}/project"
mkdir -p "$proj_dir"
printf 'version = 1\ntenant = "smoke-test"\n' > "${proj_dir}/.omhl.toml"
db_path="${tmp_dir}/omhl.db"

python3 - "$schema_sql" "$db_path" <<'PY'
import pathlib
import sqlite3
import sys

schema = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
db = sqlite3.connect(sys.argv[2])
db.executescript(schema)
db.execute("PRAGMA journal_mode = WAL;")
db.execute("PRAGMA user_version = 1;")
db.commit()
db.close()
PY

log_file="${tmp_dir}/server.log"
env -i HOME="$tmp_dir" PATH=/nonexistent "$exe" --project-dir "$proj_dir" --db "$db_path" >"$log_file" 2>&1 &
exe_pid=$!

url=""
for _ in $(seq 1 50); do
  if ! kill -0 "$exe_pid" 2>/dev/null; then
    echo "executable exited prematurely:" >&2
    cat "$log_file" >&2
    exit 1
  fi
  if grep -q '^http://127\.0\.0\.1:' "$log_file"; then
    url=$(grep -m1 '^http://127\.0\.0\.1:' "$log_file")
    break
  fi
  sleep 0.1
done

if [ -z "$url" ]; then
  echo "timed out waiting for server URL:" >&2
  cat "$log_file" >&2
  exit 1
fi

check_200() {
  local path="$1"
  local status
  status=$(curl -sS --max-time 10 -o /dev/null -w '%{http_code}' "${url}${path}")
  if [ "$status" != "200" ]; then
    echo "expected 200 on ${path}, got ${status}" >&2
    exit 1
  fi
}

check_200 "/"
check_200 "/guidelines/a.b"

index_html="${tmp_dir}/index.html"
curl -sS --max-time 10 -o "$index_html" "${url}/"
css_path=$(python3 - "$index_html" <<'PY'
import re
import sys

html = open(sys.argv[1], encoding="utf-8").read()
match = re.search(r'<link[^>]+href="([^"]+\.css)"', html)
if not match:
    sys.exit(1)
href = match.group(1)
print(href if href.startswith("/") else "/" + href)
PY
)
css_body="${tmp_dir}/styles.css"
curl -sS --max-time 10 -o "$css_body" "${url}${css_path}"
font_path=$(python3 - "$css_body" <<'PY'
import re
import sys

css = open(sys.argv[1], encoding="utf-8").read()
match = re.search(r'url\(["\']?([^"\')]+\.woff2)["\']?\)', css)
if not match:
    sys.exit(1)
ref = match.group(1).lstrip("./")
print(ref if ref.startswith("/") else "/" + ref)
PY
)

font_headers="${tmp_dir}/font-headers.txt"
font_body="${tmp_dir}/font.woff2"
font_status=$(curl -sS --max-time 10 -D "$font_headers" -o "$font_body" -w '%{http_code}' "${url}${font_path}")
if [ "$font_status" != "200" ]; then
  echo "expected 200 on ${font_path}, got ${font_status}" >&2
  exit 1
fi
if ! grep -qi '^content-type: *font/woff2' "$font_headers"; then
  echo "expected Content-Type: font/woff2 for ${font_path}" >&2
  exit 1
fi
python3 - "$font_body" <<'PY'
import sys

magic = open(sys.argv[1], "rb").read(4)
assert magic == b"wOF2", f"expected wOF2 magic, got {magic!r}"
PY

snap_body="${tmp_dir}/snapshot.json"
snap_status=$(curl -sS --max-time 10 -o "$snap_body" -w '%{http_code}' "${url}/api/snapshot")
if [ "$snap_status" != "200" ]; then
  echo "expected 200 on /api/snapshot, got ${snap_status}" >&2
  exit 1
fi

python3 - "$snap_body" <<'PY'
import json
import sys

with open(sys.argv[1], encoding="utf-8") as fh:
    data = json.load(fh)
assert data["tenant"] == "smoke-test", data
assert data["guidelines"] == [], data
assert data["checks"] == [], data
PY

set +e
kill -TERM "$exe_pid"
wait "$exe_pid"
term_rc=$?
set -e
exe_pid=""

if [ "$term_rc" -ne 0 ]; then
  echo "expected exit 0 on SIGTERM, got ${term_rc}" >&2
  exit 1
fi
