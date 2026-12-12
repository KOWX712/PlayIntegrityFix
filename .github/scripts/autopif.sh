#!/usr/bin/env bash
# Regenerate device_prop/*.prop and device_list.json from the latest Pixel Canary builds.
# Runs from the repo root, both locally and from .github/workflows/autopif.yml.
#
# Usage:
#   ./.github/scripts/autopif.sh                       # full refresh
#   ./.github/scripts/autopif.sh devices               # print the device matrix JSON
#   ./.github/scripts/autopif.sh rom MODEL PRODUCT     # refresh a single device
#   ./.github/scripts/autopif.sh prepare               # rebuild device_list.json only
#
# Local-testing knobs:
#   JOBS, WORK_DIR, DEVICE_PROP_DIR, DEVICE_LIST,
#   RETRY_MAX, RETRY_TIMEOUT, DOWNLOAD_TIMEOUT
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd -- "$SCRIPT_DIR/../.." && pwd)"

DEVICE_PROP_DIR="${DEVICE_PROP_DIR:-$ROOT_DIR/device_prop}"
DEVICE_LIST="${DEVICE_LIST:-$ROOT_DIR/device_list.json}"
WORK_DIR="${WORK_DIR:-/tmp/autopif}"
JOBS="${JOBS:-$(getconf _NPROCESSORS_ONLN 2>/dev/null || printf '4')}"
RETRY_MAX="${RETRY_MAX:-3}"
RETRY_TIMEOUT="${RETRY_TIMEOUT:-600}"
DOWNLOAD_TIMEOUT="${DOWNLOAD_TIMEOUT:-20}"

mkdir -p -- "$DEVICE_PROP_DIR" "$WORK_DIR"
DEVICE_PROP_DIR="$(cd -- "$DEVICE_PROP_DIR" && pwd -P)"
WORK_DIR="$(cd -- "$WORK_DIR" && pwd -P)"
export DEVICE_PROP_DIR DEVICE_LIST WORK_DIR JOBS RETRY_MAX RETRY_TIMEOUT DOWNLOAD_TIMEOUT

usage() {
  cat <<'EOF'
Usage: autopif.sh [all|devices|rom MODEL PRODUCT|prepare]

  all       fetch the device list, refresh every prop in parallel, export device_list.json
  devices   print the device matrix JSON
  rom       refresh a single device prop
  prepare   rebuild device_list.json from the props already on disk
EOF
}

download() {
  wget -T "$DOWNLOAD_TIMEOUT" --no-check-certificate "$1" -O "$2"
}

# Fetch the version/download pages and build the device matrix.
# Writes matrix.json and NUL-delimited model/product pairs for xargs, prints the JSON.
get_device_list() (
  local dir="$WORK_DIR/devices"
  mkdir -p -- "$dir"
  cd -- "$dir"

  download https://developer.android.com/about/versions PIXEL_VERSIONS_HTML

  local latest_beta
  latest_beta="$(grep -B4 -A2 'data-icon="preview' PIXEL_VERSIONS_HTML | grep -o 'href="/about/versions/.*[0-9]"' | cut -d\" -f2 || true)"
  if [ -z "$latest_beta" ]; then
    latest_beta="$(grep -oE 'href="/about/versions/[0-9]{2}"' PIXEL_VERSIONS_HTML | cut -d\" -f2 | sort -ru | head -n1)"
  fi

  download "https://developer.android.com$latest_beta" PIXEL_LATEST_HTML
  download "https://developer.android.com$(grep -o 'href=".*download.*"' PIXEL_LATEST_HTML | cut -d\" -f2 | sort -ru | head -n1)" PIXEL_FI_HTML
  download "https://developer.android.com$(grep -o 'href=".*download-ota.*"' PIXEL_LATEST_HTML | cut -d\" -f2 | sort -ru | head -n1)" PIXEL_OTA_HTML

  local src=FI
  if [ "$(grep 'tr id=' PIXEL_FI_HTML | sed 's;.*<tr id="\(.*\)">.*;\1;' | wc -w)" -lt \
       "$(grep 'tr id=' PIXEL_OTA_HTML | sed 's;.*<tr id="\(.*\)">.*;\1;' | wc -w)" ]; then
    src=OTA
  fi

  # Extract device information
  grep -A1 'tr id=' "PIXEL_${src}_HTML" | grep 'td' | sed 's;.*<td>\(.*\)</td>.*;\1;' > MODEL_LIST
  grep 'tr id=' "PIXEL_${src}_HTML" | sed 's;.*<tr id="\(.*\)">.*;\1_beta;' > PRODUCT_LIST

  paste MODEL_LIST PRODUCT_LIST | jq -R 'split("\t") | {model: .[0], product: .[1]}' | jq -s '{include: .}' | jq -c . > "$WORK_DIR/matrix.json"

  # NUL separation keeps model names with spaces intact when xargs splits the pairs.
  : > "$WORK_DIR/devices.nul"
  while IFS=$'\t' read -r model product; do
    [ -n "$model" ] || continue
    printf '%s\0%s\0' "$model" "$product" >> "$WORK_DIR/devices.nul"
  done < <(paste MODEL_LIST PRODUCT_LIST)

  cat "$WORK_DIR/matrix.json"
)

# Get the fingerprint and security patch for one device from Flash Tool and the bulletin.
process_rom() (
  local model="$1" product="$2"
  local dir="$WORK_DIR/rom/$product"
  mkdir -p -- "$dir"
  cd -- "$dir"

  local device="${product%_beta}"

  download https://flash.android.com PIXEL_FLASH_HTML
  local flash_key
  flash_key="$(grep -o '<body data-client-config=.*' PIXEL_FLASH_HTML | cut -d\; -f2 | cut -d\& -f1 || true)"

  curl -H "Referer: https://flash.android.com" -s "https://content-flashstation-pa.googleapis.com/v1/builds?product=$product&key=$flash_key" > PIXEL_STATION_JSON
  tac PIXEL_STATION_JSON | grep -m1 -A13 '"canary": true' > PIXEL_CANARY_JSON || true

  local id incremental
  id="$(grep 'releaseCandidateName' PIXEL_CANARY_JSON | cut -d\" -f4 || true)"
  incremental="$(grep 'buildId' PIXEL_CANARY_JSON | cut -d\" -f4 || true)"
  if [ -z "$id" ] || [ -z "$incremental" ]; then
    echo "! Failed to get pif.prop for $product"
    return 0
  fi

  local fingerprint="google/$product/$device:CANARY/$id/$incremental:user/release-keys"

  download https://source.android.com/docs/security/bulletin/pixel PIXEL_SECBULL_HTML
  local canary_id security_patch
  canary_id="$(grep '"id"' PIXEL_CANARY_JSON | sed -e 's;.*canary-\(.*\)".*;\1;' -e 's;^\(.\{4\}\);\1-;' || true)"
  security_patch="$(grep "<td>$canary_id" PIXEL_SECBULL_HTML | sed 's;.*<td>\(.*\)</td>;\1;' || true)"
  if [ -z "$security_patch" ]; then
    echo "! Failed to determine exact security patch level"
    echo "- Assuming probable security patch level from Canary build info"
    security_patch="${canary_id}-05"
  fi

  # Add corresponding first API level
  local sdk
  case "$device" in
    bluejay) sdk=32;; # Pixel 6a
    panther|cheetah) sdk=33;; # Pixel 7 Series
    lynx) sdk=33;; # Pixel 7a
    felix) sdk=33;; # Pixel Fold
    tangorpro) sdk=33;; # Pixel Tablet
    shiba|husky) sdk=34;; # Pixel 8 Series
    akita) sdk=34;; # Pixel 8a
    tokay|caiman|komodo|comet) sdk=34;; # Pixel 9 Series
    tegu) sdk=35;; # Pixel 9a
    frankel|blazer|mustang|rango) sdk=36;; # Pixel 10 Series
    stallion) sdk=35;; # Pixel 10a; Actual 36
    cubs|grizzly|kodiak|yogi) sdk=37;; # Pixel 11 Series
    *) sdk=37;;
  esac

  cat <<EOF > "$DEVICE_PROP_DIR/${product}.prop"
FINGERPRINT=$fingerprint
MANUFACTURER=Google
MODEL=$model
SECURITY_PATCH=$security_patch
DEVICE_INITIAL_SDK_INT=$sdk
EOF
)

# Replaces nick-invision/retry for a single device.
process_with_retry() (
  local model="$1" product="$2" attempt=1
  while :; do
    if timeout "$RETRY_TIMEOUT" bash -c 'set -euo pipefail; process_rom "$1" "$2"' _ "$model" "$product"; then
      return 0
    fi
    if [ "$attempt" -ge "$RETRY_MAX" ]; then
      echo "! Gave up on $product after $attempt attempt(s)" >&2
      return 1
    fi
    echo "! Retrying $product ($((attempt + 1))/$RETRY_MAX)" >&2
    attempt=$((attempt + 1))
  done
)

# Keep only devices that produced a prop, in the format consumed by the module.
export_device_list() {
  jq -r '.include[] | @json' "$WORK_DIR/matrix.json" | while IFS= read -r device; do
    product="$(printf '%s' "$device" | jq -r '.product')"
    if [ -f "$DEVICE_PROP_DIR/${product}.prop" ]; then
      printf '%s\n' "$device"
    fi
  done | jq -s '.' | jq '{include: .}' | jq '.include | map({model, product})' > "$DEVICE_LIST"
}

run_all() {
  rm -rf -- "$DEVICE_PROP_DIR"/*

  get_device_list > /dev/null

  export -f download process_rom process_with_retry
  xargs -0 -r -P "$JOBS" -n 2 bash -c 'set -euo pipefail; process_with_retry "$0" "$1"' < "$WORK_DIR/devices.nul"

  export_device_list
}

case "${1:-all}" in
  all) run_all ;;
  devices) get_device_list ;;
  rom)
    shift
    [ "$#" -eq 2 ] || { usage >&2; exit 2; }
    process_rom "$1" "$2"
    ;;
  prepare) export_device_list ;;
  -h|--help|help) usage ;;
  *) usage >&2; exit 2 ;;
esac
