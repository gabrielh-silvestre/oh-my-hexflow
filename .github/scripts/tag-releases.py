import json
import sys

tag = sys.argv[1]
mode = sys.argv[2] if len(sys.argv) > 2 else ""
if mode not in ("published", "draft"):
    sys.exit(1)
try:
    pages = json.load(sys.stdin)
except json.JSONDecodeError:
    sys.exit(1)
if not isinstance(pages, list) or not pages:
    sys.exit(1)
want_draft = mode == "draft"
for page in pages:
    if not isinstance(page, list):
        sys.exit(1)
    for release in page:
        if not isinstance(release, dict):
            sys.exit(1)
        if "tag_name" not in release or "draft" not in release or "id" not in release:
            sys.exit(1)
        if release["tag_name"] == tag and release["draft"] is want_draft:
            print(release["id"])