import { io, isKsuWebui } from 'kernelsu-alt'
import {
  BRANCH,
  CONFIG_DIR,
  GITHUB_CDN,
  GITHUB_MIRROR,
  GITHUB_RAW,
  MASTER_CONFIG_TYPES,
  PIF_CONFIG_PROP_PATH,
  PIF_PROP_PATH,
} from '../constant'
import type { AppConfig, GlobalOverrides, MasterConfigType, UserConfigData } from '../types'
import { file } from './file'
import { fallbackFetch } from './fetch'

const MASTER_SET = new Set<string>(MASTER_CONFIG_TYPES)

export function createEmptyUserConfig(): UserConfigData {
  return {
    globals: { BUILD: {}, PROP: {} },
    apps: [],
  }
}

export function isValidTargetName(name: string): boolean {
  const trimmed = name.trim()
  if (!trimmed || trimmed.length > 256) return false
  // Allow Android package/process names (letters, digits, dot, underscore, colon, hyphen).
  // Disallow whitespace, '=', '#', '/', or leading/trailing dots/colons.
  if (!/^[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z0-9_-]+)+(:[A-Za-z0-9_.:-]+)?$/.test(trimmed)) {
    return false
  }
  return true
}

export function stripInlineComment(line: string): string {
  const hashIdx = line.indexOf('#')
  return (hashIdx === -1 ? line : line.slice(0, hashIdx)).trim()
}

export function parseKeyValueLines(raw: string): Array<[string, string]> {
  const out: Array<[string, string]> = []
  for (const rawLine of raw.split(/\r?\n/)) {
    const trimmed = stripInlineComment(rawLine)
    if (!trimmed) continue
    const eqIdx = trimmed.indexOf('=')
    if (eqIdx === -1) continue
    const key = trimmed.slice(0, eqIdx).trim()
    const val = trimmed.slice(eqIdx + 1).trim()
    // Empty values are treated as misconfiguration and ignored (matches Rust backend)
    if (!key || !val) continue
    out.push([key, val])
  }
  return out
}

export function parsePifPropMap(raw: string): Record<string, string> {
  const map: Record<string, string> = {}
  for (const [k, v] of parseKeyValueLines(raw)) {
    map[k] = v
  }
  return map
}

export function parseUserConfig(raw: string): UserConfigData {
  const globals: GlobalOverrides = { BUILD: {}, PROP: {} }
  const appMap = new Map<string, AppConfig>()

  const getApp = (pkg: string): AppConfig => {
    let entry = appMap.get(pkg)
    if (!entry) {
      entry = { packageName: pkg, masters: {} }
      appMap.set(pkg, entry)
    }
    return entry
  }

  for (const [key, val] of parseKeyValueLines(raw)) {
    if (key.startsWith('BUILD.')) {
      const field = key.slice('BUILD.'.length)
      if (field) {
        globals.BUILD[field] = val
      }
      continue
    }

    if (key.startsWith('PROP.')) {
      const propKey = key.slice('PROP.'.length)
      if (propKey) {
        globals.PROP[propKey] = val
      }
      continue
    }

    const buildSubIdx = key.indexOf('.BUILD.')
    if (buildSubIdx > 0) {
      const pkg = key.slice(0, buildSubIdx)
      const field = key.slice(buildSubIdx + '.BUILD.'.length)
      if (pkg && field) {
        const app = getApp(pkg)
        if (!app.masters.BUILD) {
          app.masters.BUILD = { enabled: false, subEntries: {} }
        }
        app.masters.BUILD.subEntries[field] = val
      }
      continue
    }

    const propSubIdx = key.indexOf('.PROP.')
    if (propSubIdx > 0) {
      const pkg = key.slice(0, propSubIdx)
      const propKey = key.slice(propSubIdx + '.PROP.'.length)
      if (pkg && propKey) {
        const app = getApp(pkg)
        if (!app.masters.PROP) {
          app.masters.PROP = { enabled: false, subEntries: {} }
        }
        app.masters.PROP.subEntries[propKey] = val
      }
      continue
    }

    const lastDot = key.lastIndexOf('.')
    if (lastDot > 0) {
      const pkg = key.slice(0, lastDot)
      const suffix = key.slice(lastDot + 1)
      if (pkg && MASTER_SET.has(suffix)) {
        const master = suffix as MasterConfigType
        const app = getApp(pkg)
        const enabled = val.toLowerCase() === 'true' || val === '1'
        if (!app.masters[master]) {
          app.masters[master] = { enabled, subEntries: {} }
        } else {
          app.masters[master]!.enabled = enabled
        }
      }
    }
  }

  return {
    globals,
    apps: Array.from(appMap.values()),
  }
}

export function stringifyUserConfig(data: UserConfigData): string {
  const lines: string[] = []

  const buildEntries = Object.entries(data.globals.BUILD).filter(([k, v]) => k.trim() && v.trim())
  const propEntries = Object.entries(data.globals.PROP).filter(([k, v]) => k.trim() && v.trim())

  for (const [k, v] of buildEntries) {
    lines.push(`BUILD.${k.trim()}=${v.trim()}`)
  }
  if (buildEntries.length > 0 && propEntries.length > 0) {
    lines.push('')
  }
  for (const [k, v] of propEntries) {
    lines.push(`PROP.${k.trim()}=${v.trim()}`)
  }

  if ((buildEntries.length > 0 || propEntries.length > 0) && data.apps.length > 0) {
    lines.push('')
  }

  data.apps.forEach((app, idx) => {
    const pkg = app.packageName.trim()
    if (!pkg) return
    const appLines: string[] = []

    for (const master of MASTER_CONFIG_TYPES) {
      const entry = app.masters[master]
      if (!entry) continue
      appLines.push(`${pkg}.${master}=${entry.enabled ? 'true' : 'false'}`)
      if (master === 'BUILD' || master === 'PROP') {
        for (const [subKey, subVal] of Object.entries(entry.subEntries)) {
          const sk = subKey.trim()
          const sv = subVal.trim()
          if (sk && sv) {
            appLines.push(`${pkg}.${master}.${sk}=${sv}`)
          }
        }
      }
    }

    if (appLines.length > 0) {
      if (idx > 0 && lines.length > 0 && lines[lines.length - 1] !== '') {
        lines.push('')
      }
      lines.push(...appLines)
    }
  })

  return lines.join('\n')
}

export function normalizeFetchedPifProp(raw: string): string {
  const allowed = new Set<string>([
    'FINGERPRINT',
    'MANUFACTURER',
    'MODEL',
    'SECURITY_PATCH',
    'DEVICE_INITIAL_SDK_INT',
  ])
  const entries = parseKeyValueLines(raw).filter(([k]) => allowed.has(k))
  if (entries.length === 0) return raw.trim()
  return entries.map(([k, v]) => `${k}=${v}`).join('\n')
}

/**
 * Manages reading, writing, importing, exporting, and resetting both
 * `/data/adb/modules_config/playintegrityfix/pif.prop` and `pif.config.prop`.
 */
export class PifConfigService {
  static async ensureConfigDir(): Promise<void> {
    await file.createDirectory(CONFIG_DIR)
  }

  static async readPifPropRaw(): Promise<string> {
    if (!(await file.exist(PIF_PROP_PATH))) return ''
    return (await file.read(PIF_PROP_PATH)).trim()
  }

  static async writePifPropRaw(content: string): Promise<void> {
    await this.ensureConfigDir()
    await file.write(PIF_PROP_PATH, content)
  }

  static async readUserConfigRaw(): Promise<string> {
    if (!(await file.exist(PIF_CONFIG_PROP_PATH))) return ''
    return (await file.read(PIF_CONFIG_PROP_PATH)).trim()
  }

  static async readUserConfig(): Promise<UserConfigData> {
    const raw = await this.readUserConfigRaw()
    return parseUserConfig(raw)
  }

  static async writeUserConfig(data: UserConfigData): Promise<void> {
    await this.ensureConfigDir()
    const serialized = stringifyUserConfig(data)
    await file.write(PIF_CONFIG_PROP_PATH, serialized)
  }

  static async writeUserConfigRaw(content: string): Promise<void> {
    await this.ensureConfigDir()
    await file.write(PIF_CONFIG_PROP_PATH, content)
  }

  static async resetUserConfig(): Promise<UserConfigData> {
    const filePath = 'module/pif.config.prop'
    const text = await (await fallbackFetch([
      `${GITHUB_CDN}@${BRANCH}/${filePath}`,
      `${GITHUB_RAW}/${BRANCH}/${filePath}`,
      `${GITHUB_MIRROR}/${BRANCH}/${filePath}`,
    ], { cache: 'reload' })).text()
    const trimmed = text.trim()
    if (!trimmed) throw new Error('Empty pif.config.prop response')
    await this.writeUserConfigRaw(trimmed)
    return parseUserConfig(trimmed)
  }

  static async exportTextFile(filename: string, content: string): Promise<string> {
    const normalized = `${content.trim()}\n`
    if (io.support || (import.meta.env.DEV && !isKsuWebui())) {
      const blob = new Blob([normalized], { type: 'text/plain;charset=utf-8' })
      const url = URL.createObjectURL(blob)
      const a = document.createElement('a')
      a.href = url
      a.download = filename
      document.body.appendChild(a)
      a.click()
      a.remove()
      setTimeout(() => URL.revokeObjectURL(url), 1000)
      return filename
    }

    const dst = `/storage/emulated/0/Download/${filename}`
    await file.write(dst, normalized)
    return filename
  }
}
