import { isKsuWebui, pm } from 'kernelsu-alt'
import type { PackageInfoPerUid } from 'kernelsu-alt'
import type { InstalledApp } from '../types'

const DEV_MOCK_APPS: InstalledApp[] = [
  { packageName: 'com.google.android.gms', appName: 'Google Play services', isSystem: true },
  { packageName: 'com.android.vending', appName: 'Google Play Store', isSystem: true },
  { packageName: 'io.github.vvb2060.keyattestation', appName: 'Key Attestation', isSystem: false },
  { packageName: 'cc.kowx712.piftest', appName: 'PIF Test', isSystem: false },
]

let cachedApps: InstalledApp[] | null = null
let cachedPkgSet: Set<string> | null = null

export async function loadInstalledApps(force = false): Promise<InstalledApp[]> {
  if (!force && cachedApps) return cachedApps

  if (import.meta.env.DEV && !isKsuWebui()) {
    cachedApps = DEV_MOCK_APPS
    cachedPkgSet = new Set(DEV_MOCK_APPS.map(a => a.packageName))
    return cachedApps
  }

  const pkgs = await pm.listPackages('all').catch(() => [] as string[])
  let infos: PackageInfoPerUid[] = []
  try {
    infos = (await pm.getPackagesInfo(pkgs)).filter(
      (info): info is PackageInfoPerUid => !('error' in info),
    )
  } catch {
    infos = []
  }

  const infoByPkg = new Map<string, PackageInfoPerUid>()
  for (const info of infos) {
    const prev = infoByPkg.get(info.packageName)
    if (!prev || (prev.userId !== 0 && info.userId === 0)) {
      infoByPkg.set(info.packageName, info)
    }
  }

  const list: InstalledApp[] = pkgs.map(pkg => {
    const info = infoByPkg.get(pkg)
    return {
      packageName: pkg,
      appName: info?.appLabel || pkg,
      isSystem: info?.isSystem ?? false,
    }
  })

  list.sort((a, b) => a.appName.localeCompare(b.appName))

  cachedApps = list
  cachedPkgSet = new Set(pkgs)
  return list
}

export function getInstalledPackageSet(): Set<string> | null {
  return cachedPkgSet
}
