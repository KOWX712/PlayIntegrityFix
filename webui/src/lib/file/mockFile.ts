import {
  CONFIG_DIR,
  MODDIR,
  PIF_CONFIG_PROP_PATH,
  PIF_PROP_PATH,
  SCRIPT_ONLY_FLAG,
} from '../../constant'
import { File } from './file'

const MOCK_PIF_PROP = `FINGERPRINT=google/panther_beta/panther:CANARY/ZP11.261120.006/17159518:user/release-keys
MANUFACTURER=Google
MODEL=Pixel 7
SECURITY_PATCH=2026-12-05
DEVICE_INITIAL_SDK_INT=33`

const MOCK_PIF_CONFIG_PROP = `BUILD.MODEL=Pixel 9 Pro
BUILD.MANUFACTURER=Google

PROP.ro.boot.verifiedbootstate=green

com.google.android.gms.unstable.BUILD=true
com.google.android.gms.unstable.PROP=true
com.google.android.gms.unstable.PROP.ro.product.model=Pixel 9 Pro
com.google.android.gms.unstable.PROP.ro.boot.vbmeta.device_state=locked
com.google.android.gms.unstable.PROVIDER=false
com.google.android.gms.unstable.SIGNATURE=false

com.android.vending.BUILD=true
com.android.vending.BUILD.SDK_INT=32
com.android.vending.PROP=true`

const MOCK_MODULE_PROP_WORKING = `id=playintegrityfix
name=Play Integrity Fix
version=v5.0-inject-rs
versionCode=50364
description=[✅ Working, injected into 2 apps] Universal modular fix for Play Integrity on devices running Android 8-17`

const MOCK_MODULE_PROP_SCRIPT_ONLY = `id=playintegrityfix
name=Play Integrity Fix
version=v5.0-inject-rs
versionCode=50364
description=[⏹ Script-only mode enabled, not injecting] Universal modular fix for Play Integrity on devices running Android 8-17`

/**
 * In-memory mock File backend used only in Vite DEV mode when running outside KernelSU WebUI.
 */
export class MockFile extends File {
  private files = new Map<string, string>([
    [PIF_PROP_PATH, MOCK_PIF_PROP],
    [PIF_CONFIG_PROP_PATH, MOCK_PIF_CONFIG_PROP],
    [`${MODDIR}/module.prop`, MOCK_MODULE_PROP_WORKING],
  ])

  private dirs = new Set<string>([
    CONFIG_DIR,
    MODDIR,
    '/data/adb/modules/tricky_store',
  ])

  async exist(path: string): Promise<boolean> {
    return this.files.has(path) || this.dirs.has(path)
  }

  async isDirectory(path: string): Promise<boolean> {
    return this.dirs.has(path)
  }

  async read(path: string): Promise<string> {
    const content = this.files.get(path)
    if (content === undefined) {
      throw new Error(`MockFile.read failed: ${path} does not exist`)
    }
    return content
  }

  async write(path: string, data: string): Promise<void> {
    this.files.set(path, `${data.trim()}\n`)
  }

  async move(src: string, dst: string): Promise<void> {
    const content = this.files.get(src)
    if (content === undefined) {
      throw new Error(`MockFile.move failed: ${src} does not exist`)
    }
    this.files.set(dst, content)
    this.files.delete(src)
  }

  async copy(src: string, dst: string): Promise<void> {
    if (src === dst) return
    const content = this.files.get(src)
    if (content === undefined) {
      throw new Error(`MockFile.copy failed: ${src} does not exist`)
    }
    this.files.set(dst, content)
  }

  async delete(path: string): Promise<void> {
    this.files.delete(path)
    this.dirs.delete(path)
    if (path === SCRIPT_ONLY_FLAG) {
      this.files.set(`${MODDIR}/module.prop`, MOCK_MODULE_PROP_WORKING)
    }
  }

  async createFile(path: string): Promise<void> {
    if (!this.files.has(path)) {
      this.files.set(path, '')
    }
    if (path === SCRIPT_ONLY_FLAG) {
      this.files.set(`${MODDIR}/module.prop`, MOCK_MODULE_PROP_SCRIPT_ONLY)
    }
  }

  async createDirectory(dir: string): Promise<void> {
    this.dirs.add(dir)
  }

  async setExecutable(path: string): Promise<void> {
    if (!this.files.has(path) && !this.dirs.has(path)) {
      throw new Error(`MockFile.setExecutable failed: ${path} does not exist`)
    }
  }
}
