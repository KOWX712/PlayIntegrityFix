import {
  BRANCH,
  GITHUB_CDN,
  GITHUB_MIRROR,
  GITHUB_RAW,
  MODDIR,
  PIF_PROP_PATH,
  SYNC_SECURITY_PATCH_FLAG,
} from '../constant'
import type { DeviceInfo } from '../types'
import { Cli } from './Cli'
import { fallbackFetch } from './fetch'
import { file } from './file'
import { i18n } from './I18n'
import { normalizeFetchedPifProp, PifConfigService } from './PifConfig'

export type StreamWriter = (line: string, isError?: boolean) => void

const CRC32_TABLE = (() => {
  const table = new Uint32Array(256)
  for (let i = 0; i < 256; i++) {
    let c = i
    for (let j = 0; j < 8; j++) {
      c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1
    }
    table[i] = c >>> 0
  }
  return table
})()

function crc32Hex(text: string): string {
  const bytes = new TextEncoder().encode(text)
  let crc = 0xffffffff
  for (let i = 0; i < bytes.length; i++) {
    crc = CRC32_TABLE[(crc ^ bytes[i]) & 0xff] ^ (crc >>> 8)
  }
  return ((crc ^ 0xffffffff) >>> 0).toString(16).padStart(8, '0')
}

/**
 * Handles fetching `pif.prop` (via GitHub or local `autopif.sh`), `autopif.sh` OTA updates,
 * and fetching the remote Pixel device list.
 */
export class UpdateService {
  static async fetchFromGithub(product: string, write: StreamWriter): Promise<boolean> {
    write('[+] ' + i18n.t('output_fetching_from_github', 'Fetching pif.prop from GitHub...'))
    write('')

    try {
      const filePath = `bot/device_prop/${product}.prop`
      const raw = await (await fallbackFetch([
        `${GITHUB_CDN}@${filePath}`,
        `${GITHUB_RAW}/${filePath}`,
        `${GITHUB_MIRROR}/${filePath}`,
      ], { cache: 'reload' })).text()

      const cleanProp = normalizeFetchedPifProp(raw)
      await PifConfigService.writePifPropRaw(cleanProp)
      cleanProp.split('\n').forEach((line) => write(line))
      write('')
      write(`- new pif.prop saved to ${PIF_PROP_PATH}`)
      write('')

      // Sync security patch if TrickyStore is active and sync_security_patch flag is enabled
      const TS_DIR = '/data/adb/modules/tricky_store'
      const [tsDir, tsDisabled, autoPatch] = await Promise.all([
        file.isDirectory(TS_DIR).catch(() => false),
        file.exist(`${TS_DIR}/disable`).catch(() => false),
        file.exist(SYNC_SECURITY_PATCH_FLAG).catch(() => false),
      ])
      if (tsDir && !tsDisabled && autoPatch) {
        const res = await Cli.runSecurityPatch()
        if (res.stdout.trim()) {
          res.stdout.trim().split('\n').forEach((l) => write(l))
        }
        if (res.errno !== 0 && res.stderr.trim()) {
          write(res.stderr.trim(), true)
        }
      }

      write('[+] Done!')
      return true
    } catch (error: unknown) {
      const msg = error instanceof Error ? error.message : String(error)
      write(`[!] ${i18n.t('output_error_fetching_pif_prop', 'Failed to fetch pif.prop')}: ${msg}`, true)
      return false
    }
  }

  static runAutopif(
    model: string | null | undefined,
    product: string | null | undefined,
    write: StreamWriter,
  ): Promise<number> {
    const opts: { env?: Record<string, string> } = {}
    if (model && product) {
      opts.env = { MODEL: `"${model}"`, PRODUCT: `"${product}"` }
    }

    const child = Cli.runAutopifScript(opts)
    child.stdout.on('data', (data: string) => {
      for (const line of data.split(/\r?\n/)) write(line, false)
    })
    child.stderr.on('data', (data: string) => {
      for (const line of data.split(/\r?\n/)) {
        if (line) write(line, true)
      }
    })

    return new Promise<number>((resolve) => {
      child.on('exit', (code: number) => {
        write('')
        resolve(code)
      })
      child.on('error', (err: Error) => {
        write(`[!] ${err.message}`, true)
        resolve(1)
      })
    })
  }

  static async runAutopifOta(write: StreamWriter): Promise<boolean> {
    try {
      const filePath = `${BRANCH}/module/autopif.sh`
      const raw = await (await fallbackFetch([
            `${GITHUB_CDN}@${filePath}`,
            `${GITHUB_RAW}/${filePath}`,
            `${GITHUB_MIRROR}/${filePath}`,
          ], { cache: 'no-store' })).text()

      const autopifPath = `${MODDIR}/autopif.sh`
      const remoteHash = crc32Hex(raw)
      const localHash = await Cli.crc32(autopifPath)

      if (remoteHash === localHash) return false

      await file.write(autopifPath, raw)
      await file.setExecutable(autopifPath).catch(() => {})
      write('[+] ' + i18n.t('output_autopif_updated', 'autopif.sh updated'))
      return true
    } catch {
      return false
    }
  }

  static async fetchDeviceList(): Promise<DeviceInfo[]> {
    try {
      const filePath = 'bot/device_list.json'
      const devices: DeviceInfo[] = await (await fallbackFetch([
        `${GITHUB_CDN}@${filePath}`,
        `${GITHUB_RAW}/${filePath}`,
        `${GITHUB_MIRROR}/${filePath}`,
      ], { cache: 'reload' })).json()

      if (!Array.isArray(devices)) throw new Error('Invalid device list format')
      return devices.filter((d): d is DeviceInfo => !!(d.model && d.product))
    } catch {
      return []
    }
  }
}
