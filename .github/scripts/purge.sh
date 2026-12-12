#!/usr/bin/env bash
# Purge the jsdelivr cache for the bot branch data files.
# GITHUB_REPOSITORY / BOT_REF / DEVICE_PROP_DIR can be overridden for local runs.
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd -- "$SCRIPT_DIR/../.." && pwd)"

DEVICE_PROP_DIR="${DEVICE_PROP_DIR:-$ROOT_DIR/device_prop}"
REPO="${GITHUB_REPOSITORY:-$(git -C "$ROOT_DIR" remote get-url origin 2>/dev/null | sed -E 's#\.git$##; s#^.*github\.com[:/]([^/]+/[^/]+)$#\1#' || true)}"
REF="${BOT_REF:-bot}"

if [ -z "$REPO" ]; then
  echo "! Cannot determine repository; set GITHUB_REPOSITORY=owner/repo" >&2
  exit 1
fi

echo "Purging jsdelivr cache for $REPO@$REF ..."
curl -s "https://purge.jsdelivr.net/gh/$REPO@$REF/device_list.json" || echo "Failed to purge cache for device_list.json"

for prop_file in "$DEVICE_PROP_DIR"/*.prop; do
  [ -f "$prop_file" ] || continue
  curl -s "https://purge.jsdelivr.net/gh/$REPO@$REF/device_prop/$(basename -- "$prop_file")" || echo "Failed to purge cache for $prop_file"
done

echo "Cache purge complete"
