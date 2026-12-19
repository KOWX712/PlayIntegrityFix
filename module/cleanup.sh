MODDIR=/data/adb/modules/playintegrityfix

if [ -f "$MODDIR/disable" ]; then
  cat "$MODDIR/module.prop.orig" > "$MODDIR/module.prop"
  rm /data/adb/service.d/.pif_cleanup.sh
fi
