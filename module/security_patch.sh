#!/bin/sh

# Tricky Store Security Patch Util

MODDIR="/data/adb/modules/playintegrityfix"
CONFIG_DIR="/data/adb/modules_config/playintegrityfix"
AUTO_FLAG="$CONFIG_DIR/sync_security_patch"
PIFPROP="$CONFIG_DIR/pif.prop"
PIFCONFIG="$CONFIG_DIR/pif.config.prop"
TAG="[AutoSecurityPatch]"

# Supported TS runtime
TS="/data/adb/modules/tricky_store"
OMK="/data/adb/modules/oh_my_keymint"
TEES="/data/adb/modules/teesim"

if [ -d "$TS" ] && [ ! -e "$TS/disable" ]; then
    RUNTIME="$TS"
elif [ -d "$OMK" ] && [ ! -e "$OMK/disable" ]; then
    RUNTIME="$OMK"
elif [ -d "$TEES" ] && [ ! -e "$TEES/disable" ]; then
    RUNTIME="$TEES"
fi

case "$1" in
    --enable) mkdir -p "$CONFIG_DIR"; touch "$AUTO_FLAG";;
    --disable) rm -f "$AUTO_FLAG"; exit;;
esac

log() {
    echo "$TAG $@"
}

die() {
    log "$@" >&2
    exit 1
}

update_ts() {
    local PATCH_DATE="$1"
    local PATCH_LONG="$(printf '%s' "$PATCH_DATE" | tr -d '-')"
    local PATCH_SHORT="$(printf '%.6s' "$PATCH_LONG")"
    local PATCH_PATH="/data/adb/tricky_store/security_patch.txt"

    log "TrickyStore detected"
    if grep -q "^system=" "$PATCH_PATH" 2>/dev/null; then
        sed -i "s|^system=.*|system=$PATCH_SHORT|" "$PATCH_PATH"
    elif grep -q "^all=" "$PATCH_PATH" 2>/dev/null; then
        sed -i "s|^all=.*|all=$PATCH_LONG|" "$PATCH_PATH"
    else
        echo "system=$PATCH_SHORT" >> "$PATCH_PATH"
    fi
    log "Security patch updated in $PATCH_PATH"
}

update_tees() {
    local PATCH_DATE="$1"
    local PATCH_SHORT="$(printf '%.7s' "$PATCH_DATE")"
    local PATCH_PATH="/data/adb/teesim/config.json"

    if [ -f "$PATCH_PATH" ] && grep -q '"system"[[:space:]]*:' "$PATCH_PATH"; then
        sed -i "s|\"system\"[[:space:]]*:[[:space:]]*\"[^\"]*\"|\"system\": \"$PATCH_SHORT\"|g" "$PATCH_PATH"
        log "Security patch updated in $PATCH_PATH"
    else
        die "Error: No configurable security patch found in $PATCH_PATH."
    fi
}

update_omk() {
    local PATCH_DATE="$1"
    local PATCH_PATH="/data/misc/keystore/omk/config.toml"

    echo "- OhMyKeymint detected"
    if [ -f "$PATCH_PATH" ] && grep -q "^os_patchlevel" "$PATCH_PATH"; then
        sed -i "s|^os_patchlevel.*|os_patchlevel = \"$PATCH_DATE\"|g" "$PATCH_PATH"
        log "Security patch updated in $PATCH_PATH"
    else
        die "Error: No configurable security patch found in $PATCH_PATH."
    fi
}

SECURITY_PATCH="$(grep "^BUILD\.SECURITY_PATCH=" "$PIFCONFIG" 2>/dev/null | tail -n 1 | cut -d '=' -f 2 || true)"
[ "$SECURITY_PATCH" = "false" ] && SECURITY_PATCH=""
[ -z "$SECURITY_PATCH" ] && SECURITY_PATCH="$(grep "^SECURITY_PATCH=" "$PIFPROP" 2>/dev/null | tail -n 1 | cut -d '=' -f 2 || true)"
[ -z "$SECURITY_PATCH" ] && die "Error: No security patch found."

case "$RUNTIME" in
    "$TS") update_ts "$SECURITY_PATCH";;
    "$OMK") update_omk "$SECURITY_PATCH";;
    "$TEES") update_tees "$SECURITY_PATCH";;
    *) die "Error: No supported runtime found.";;
esac
