export const REPOSITORY = 'KOWX712/PlayIntegrityFix'
export const BRANCH = 'inject_rs'
export const MODDIR = '/data/adb/modules/playintegrityfix'

export const CONFIG_DIR = '/data/adb/modules_config/playintegrityfix'
export const PIF_PROP_PATH = `${CONFIG_DIR}/pif.prop`
export const PIF_CONFIG_PROP_PATH = `${CONFIG_DIR}/pif.config.prop`
export const SCRIPT_ONLY_FLAG = `${CONFIG_DIR}/script_only`
export const SYNC_SECURITY_PATCH_FLAG = `${CONFIG_DIR}/sync_security_patch`

export const SECURITY_PATCH_RUNTIMES = [
  '/data/adb/modules/tricky_store',
  '/data/adb/modules/oh_my_keymint',
  '/data/adb/modules/teesim',
] as const

export const GITHUB_CDN = `https://fastly.jsdelivr.net/gh/${REPOSITORY}`
export const GITHUB_RAW = `https://raw.githubusercontent.com/${REPOSITORY}`
export const GITHUB_MIRROR = `https://gh.sevencdn.com/${GITHUB_RAW}`

export const LOCAL_STORAGE_TAG = 'pif'
export const LOCAL_STORAGE_LANG_KEY = `${LOCAL_STORAGE_TAG}_webui_lang`
export const LOCAL_STORAGE_SHOW_SYSTEM_APPS_KEY = `${LOCAL_STORAGE_TAG}_webui_show_system_apps`

export const PRIMARY_GLOBAL_FIELDS = [
  'FINGERPRINT',
  'MANUFACTURER',
  'MODEL',
  'SECURITY_PATCH',
  'DEVICE_INITIAL_SDK_INT',
] as const

export const DERIVED_GLOBAL_FIELDS = [
  'BRAND',
  'PRODUCT',
  'DEVICE',
  'RELEASE',
  'ID',
  'INCREMENTAL',
  'TYPE',
  'TAGS',
] as const

export const BUILD_FIELDS = [
  ...PRIMARY_GLOBAL_FIELDS,
  ...DERIVED_GLOBAL_FIELDS,
  'SDK_INT',
  'BOARD',
  'HARDWARE',
  'CODENAME',
] as const

export const GLOBAL_CONFIG_TYPES = ['BUILD', 'PROP'] as const

export const MASTER_CONFIG_TYPES = ['BUILD', 'PROP', 'PROVIDER', 'SIGNATURE'] as const
