# PlayIntegrityFix Configuration

- Since v5.0 inject-rs, PIF configs live in `/data/adb/modules_config/playintegrityfix`, old configuration will not be migrated and will no longer take effect.
- Ease of use: config via built-in WebUI. You can configure manaully with following guide if you prefer.
- All configuration take effect immediately, no need to kill target app after making changes.

## pif.prop

- Global configuration for PIF, this file will be loaded by all injected apps.
- [autopif.sh](../module/autopif.sh) or WebUI `fetch` will only update this file.
- Format:
  ```properties
  FINGERPRINT=google/panther_beta/panther:CANARY/ZP11.261120.006/17159518:user/release-keys
  MANUFACTURER=Google
  MODEL=Pixel 7
  SECURITY_PATCH=2026-12-05
  DEVICE_INITIAL_SDK_INT=33
  ```

## pif.config.prop

- User customized configuration, autopif or module update will never modify this file.
- Format:
  ```properties
  # Optional configurable global BUILD field override
  BUILD.FINGERPRINT=            # empty field will be ignored
  BUILD.MANUFACTURER=
  BUILD.MODEL=false             # set to false to opt-out the field
  BUILD.SECURITY_PATCH=
  BUILD.DEVICE_INITIAL_SDK_INT=

  # Global fields bellow will be parse from FINGERPRINT automatically if not provided
  BUILD.BRAND=
  BUILD.PRODUCT=
  BUILD.DEVICE=
  BUILD.RELEASE=
  BUILD.ID=
  BUILD.INCREMENTAL=
  BUILD.TYPE=
  BUILD.TAGS=

  # Optional custom global PROP field apply to all configured process with master switch enabled
  PROP.ro.boot.verifiedbootstate=green

  # Per-app configuration example
  # available master switch: BUILD, PROP, PROVIDER, SIGNATURE, while BUILD and PROP provide sub-configurations.
  # DroidGuard
  com.google.android.gms.unstable.BUILD=true
  com.google.android.gms.unstable.PROP=true
  com.google.android.gms.unstable.PROVIDER=false
  com.google.android.gms.unstable.SIGNATURE=false
  # Play Store
  com.android.vending.BUILD=true                  # BUILD sub-configuration will not take effect if BUILD is set to false
  com.android.vending.BUILD.MODEL=Pixel 6         # to override global value
  com.android.vending.BUILD.MANUFACTURER=false    # don't spoof build manufacturer field
  com.android.vending.PROP=true                   # PROP sub-configuration will not take effect if PROP is set to false
  com.android.vending.PROP.ro.debuggable=0        # custom prop spoof
  # Other package support: PIF now is not limited to DroidGuard and PlayStore, you can scope any app you want
  io.github.vvb2060.keyattestation.BUILD=true
  io.github.vvb2060.keyattestation.PROP=true
  ```

## script_only

- Creating this flag will disable injection immediately, removing this flag will also take effect immediately.

## sync_security_patch

- Creating this file will automatically sync security patch to TrickyStore/TEESim/OMK security patch files on next pif.prop update. Removing this flag will not restore the original security patch files.
- PIF will only update the system patch (aka os patch in some runtime), boot patch and vendor patch will remain unchanged.
