import { exec, isKsuWebui, spawn, toast } from 'kernelsu-alt'
import {
  MODDIR,
  PIF_CONFIG_PROP_PATH,
  PIF_PROP_PATH,
  SECURITY_PATCH_RUNTIMES,
  SYNC_SECURITY_PATCH_FLAG,
} from '../constant'
import type { ModuleInfo, ParsedModuleStatus } from '../types'
import { file } from './file'
import { parsePifPropMap } from './PifConfig'

const ROOT_PATH = '/data/adb/magisk:/data/adb/ksu/bin:/data/adb/ap/bin:$PATH'

export interface SpawnHandle {
  kill: () => Promise<void>
}

export function parseModuleStatus(description: string): ParsedModuleStatus {
  const trimmed = description.trim()
  if (/^\[[^\]]*Module is updated/i.test(trimmed)) {
    return { kind: 'updated' }
  }
  if (/^\[[^\]]*Script-only mode/i.test(trimmed)) {
    return { kind: 'script_only' }
  }
  if (/^\[[^\]]*Config not found/i.test(trimmed)) {
    return { kind: 'no_config' }
  }
  if (/^\[[^\]]*Injection failed/i.test(trimmed)) {
    return { kind: 'inject_failure' }
  }
  const injectedMatch = /^\[[^\]]*Working,\s*injected into (\d+) apps?/i.exec(trimmed)
  if (injectedMatch) {
    return { kind: 'working', injectedCount: Number.parseInt(injectedMatch[1], 10) }
  }
  if (/^\[[^\]]*Working/i.test(trimmed)) {
    return { kind: 'working', injectedCount: 0 }
  }
  return { kind: 'inactive' }
}

export class Cli {
  static async loadModuleInfo(): Promise<ModuleInfo> {
    let content = ''
    try {
      content = await file.read(`${MODDIR}/module.prop`)
    } catch {
      const { errno, stdout } = await exec(`cat ${MODDIR}/module.prop`)
      if (errno === 0) content = stdout
    }
    const prop = parsePifPropMap(content)
    const version = prop.version ?? ''
    const versionCode = prop.versionCode ?? ''
    const description = prop.description ?? ''
    return {
      version,
      versionCode,
      description,
      status: parseModuleStatus(description),
    }
  }

  /**
   * Returns 'outdated' if active SECURITY_PATCH (from pif.config.prop override or pif.prop)
   * is older than 60 days.
   */
  static async checkPropDate(): Promise<'outdated' | ''> {
    try {
      let patchDate = ''
      if (await file.exist(PIF_CONFIG_PROP_PATH)) {
        const cfgMap = parsePifPropMap(await file.read(PIF_CONFIG_PROP_PATH))
        const override = cfgMap['BUILD.SECURITY_PATCH']
        if (override && override.toLowerCase() !== 'false') {
          patchDate = override
        }
      }
      if (!patchDate && (await file.exist(PIF_PROP_PATH))) {
        const propMap = parsePifPropMap(await file.read(PIF_PROP_PATH))
        patchDate = propMap.SECURITY_PATCH ?? ''
      }
      if (!patchDate) return ''
      const epochMs = Date.parse(patchDate)
      if (Number.isNaN(epochMs)) return ''
      const diffSec = (Date.now() - epochMs) / 1000
      return diffSec > 5184000 ? 'outdated' : ''
    } catch {
      return ''
    }
  }

  static async checkSELinux(): Promise<string> {
    const { errno, stdout } = await exec('getenforce')
    if (errno !== 0) return ''
    return stdout.trim()
  }

  static async checkRomSignature(): Promise<string> {
    const { errno, stdout } = await exec('unzip -l /system/etc/security/otacerts.zip | grep -oE "testkey|releasekey"')
    if (errno !== 0) return ''
    return stdout.trim()
  }

  static async hasSupportedSecurityPatchRuntime(): Promise<boolean> {
    const checks = await Promise.all(
      SECURITY_PATCH_RUNTIMES.map(async (dir) => {
        const [exists, disabled] = await Promise.all([
          file.isDirectory(dir).catch(() => false),
          file.exist(`${dir}/disable`).catch(() => false),
        ])
        return exists && !disabled
      }),
    )
    return checks.some(Boolean)
  }

  static runSecurityPatch(): ReturnType<typeof exec> {
    return exec(`sh ${MODDIR}/security_patch.sh`, { env: { PATH: ROOT_PATH }})
  }

  static runAutopifScript(opts?: { env?: Record<string, string> }) {
    return spawn('sh', [`${MODDIR}/autopif.sh`], opts)
  }

  static async crc32(path: string): Promise<string> {
    const { errno, stdout } = await exec(`busybox crc32 "${path}"`, { env: { PATH: ROOT_PATH }})
    if (errno !== 0) return ''
    return stdout.trim().split(/\s+/)[0]?.toLowerCase() ?? ''
  }

  /**
   * Non-blocking logcat stream filtered to tag `PIF`.
   * Captures the exact `exec` PID so closing the Logs page cleanly kills only this logcat.
   */
  static spawnPifLogcat(
    onLine: (line: string, isError?: boolean) => void,
    onExit?: (code: number) => void,
  ): SpawnHandle {
    if (!isKsuWebui()) {
      if (import.meta.env.DEV) {
        onLine('12-19 18:00:00.101 V/PIF     ( 1001): verbose trace: loaded 2 targets')
        onLine('12-19 18:00:00.205 D/PIF     ( 1001): companion: inotify watching /data/adb/modules_config/playintegrityfix')
        onLine('12-19 18:00:01.012 I/PIF     ( 2450): spoofed Build & props for com.google.android.gms.unstable')
        onLine('12-19 18:00:01.410 W/PIF     ( 2450): SECURITY_PATCH override active from pif.config.prop')
        onLine('12-19 18:00:02.008 E/PIF     ( 2450): example error line (dev mock)')
      } else {
        onLine('[dev] logcat streaming requires KernelSU WebUI runtime.')
      }
      return { kill: async () => {} }
    }

    let childPid: number | null = null
    let killed = false
    let exited = false

    const child = spawn('sh', ['-c', 'echo "__PIF_LOGCAT_PID__=$$"; exec logcat -v time -s PIF'])

    child.stdout.on('data', (chunk: string) => {
      if (killed) return
      for (const line of chunk.split(/\r?\n/)) {
        if (line.startsWith('__PIF_LOGCAT_PID__=')) {
          const parsed = parseInt(line.slice('__PIF_LOGCAT_PID__='.length).trim(), 10)
          if (!Number.isNaN(parsed) && parsed > 1) {
            childPid = parsed
            if (killed) {
              exec(`kill -9 ${childPid}`).catch(() => {})
            }
          }
          continue
        }
        onLine(line, false)
      }
    })

    child.stderr.on('data', (chunk: string) => {
      if (killed) return
      for (const line of chunk.split(/\r?\n/)) {
        if (line) onLine(line, true)
      }
    })

    child.on('exit', (code: number) => {
      exited = true
      onExit?.(code)
    })

    return {
      kill: async () => {
        killed = true
        if (!exited && childPid !== null) {
          await exec(`kill -9 ${childPid}`).catch(() => {})
        }
      },
    }
  }

  static openLink(url: string) {
    toast(`Redirecting to ${url}`)
    setTimeout(() => {
      exec(`am start -a android.intent.action.VIEW -d ${url}`)
        .then(({ errno }) => {
          if (errno !== 0) window.open(url, '_blank')
        })
        .catch(() => window.open(url, '_blank'))
    }, 100)
  }

  static async toggleAutoSecurityPatch(enable: boolean): Promise<void> {
    if (enable) {
      await file.createFile(SYNC_SECURITY_PATCH_FLAG)
    } else {
      await file.delete(SYNC_SECURITY_PATCH_FLAG)
    }
  }
}
