#!/bin/sh

# Tricky Store Security Patch Util

MODDIR="/data/adb/modules/playintegrityfix"
CONFIG_DIR="/data/adb/modules_config/playintegrityfix"
AUTO_FLAG="$CONFIG_DIR/sync_security_patch"
PIFPROP="$CONFIG_DIR/pif.prop"
PIFCONFIG="$CONFIG_DIR/pif.config.prop"

case "$1" in
    --enable) mkdir -p "$CONFIG_DIR"; touch "$AUTO_FLAG";;
    --disable) rm -f "$AUTO_FLAG" "$MODDIR/system.prop"; exit;;
esac

if [ ! -f "$PIFPROP" ]; then
    echo "! No pif.prop found, aborting..."
    exit 1
fi

TS_MODPROP="/data/adb/modules/tricky_store/module.prop"

if [ -f "$TS_MODPROP" ]; then
    # James Clef's TrickyStore fork (GitHub@qwq233/TrickyStore)
    if grep -q "James" "/data/adb/modules/tricky_store/module.prop" && ! grep -q "beakthoven" "/data/adb/modules/tricky_store/module.prop"; then
        FILE_NAME="devconfig.toml"
    else # Official behaviour, supported since 158 version, no extra checking here
        FILE_NAME="security_patch.txt"
    fi
else
    echo "! Tricky Store not found, aborting..."
    exit 1
fi

TARGET_FILE="/data/adb/tricky_store/$FILE_NAME"
SECURITY_PATCH=""
if [ -f "$PIFCONFIG" ]; then
    CFG_PATCH="$(grep "^SECURITY_PATCH=" "$PIFCONFIG" | tail -n 1 | cut -d= -f2 | cut -d'#' -f1 | tr -d ' \t\r')"
    if [ -n "$CFG_PATCH" ] && [ "$CFG_PATCH" != "false" ]; then
        SECURITY_PATCH="$CFG_PATCH"
    fi
fi
if [ -z "$SECURITY_PATCH" ]; then
    SECURITY_PATCH="$(grep "^SECURITY_PATCH=" "$PIFPROP" | tail -n 1 | cut -d= -f2 | cut -d'#' -f1 | tr -d ' \t\r')"
fi
SHORT_PATCH="$(echo "$SECURITY_PATCH" | awk -F- '{print $1 $2}')"

# Some device might need `system=prop` to get integrity so we keep the previous behaviour
if [ -s "$TARGET_FILE" ] && grep -q "^system=prop" "$TARGET_FILE"; then
    SYSTEM="prop"
else
    SYSTEM="$SHORT_PATCH"
fi

if [ "$FILE_NAME" = "security_patch.txt" ]; then
    {
        echo "system=$SYSTEM"
        echo "boot=$SECURITY_PATCH"
        echo "vendor=$SECURITY_PATCH"
    } > "$TARGET_FILE"
elif [ "$FILE_NAME" = "devconfig.toml" ]; then
    if grep -q "^securityPatch" "$TARGET_FILE"; then
        sed -i "s/^securityPatch .*/securityPatch = \"$SECURITY_PATCH\"/" "$TARGET_FILE"
    else
        # This is no longer needed for newer version of qwq233 fork but keep it for compatibility
        if ! grep -q "^\\[deviceProps\\]" "$TARGET_FILE"; then
            echo "securityPatch = \"$SECURITY_PATCH\"" >> "$TARGET_FILE"
        else
            sed -i "s/^\[deviceProps\]/securityPatch = \"$SECURITY_PATCH\"\n&/" "$TARGET_FILE"
        fi
    fi
fi

cat << EOF > $MODDIR/system.prop
ro.build.version.security_patch=$SECURITY_PATCH
ro.vendor.build.security_patch=$SECURITY_PATCH
EOF

PROPS="ro.build.version.security_patch ro.vendor.build.security_patch"

if resetprop --help | grep -q "compact" 2>&1; then
    for PROP in $PROPS; do
        resetprop -n "$PROP" "$SECURITY_PATCH"
    done
    resetprop -c >/dev/null 2>&1 || true
elif resetprop --help | grep -q "rebuild" 2>&1; then
    for PROP in $PROPS; do
        resetprop -n "$PROP" "$SECURITY_PATCH"
        resetprop -c $(resetprop -Z "$PROP") >/dev/null 2>&1 || true
    done
fi
