import { useCallback, useEffect, useRef, useState } from 'react'
import { Download } from './components/Icon'
import { SnackbarProvider, useSnackbar } from './components/Snackbar'
import { SCRIPT_ONLY_FLAG, SYNC_SECURITY_PATCH_FLAG } from './constant'
import { useI18n } from './hooks/useI18n'
import { NavigationProvider, useNavigation, type TerminalTask } from './hooks/useNavigation'
import { getInstalledPackageSet, loadInstalledApps } from './lib/AppLoader'
import { Cli } from './lib/Cli'
import { file } from './lib/file'
import { i18n } from './lib/I18n'
import { createEmptyUserConfig, parsePifPropMap, PifConfigService } from './lib/PifConfig'
import { UpdateService } from './lib/Update'
import CustomConfigPage from './pages/CustomConfigPage'
import GlobalConfigPage from './pages/GlobalConfigPage'
import HomePage from './pages/HomePage'
import TerminalPage, { type TerminalAction } from './pages/TerminalPage'
import type { DeviceInfo, ModuleInfo, OutputLine, UserConfigData } from './types'

function AppContent() {
  const { route, routeKey, direction } = useNavigation()
  const { t } = useI18n()
  const snackbar = useSnackbar()

  const [moduleInfo, setModuleInfo] = useState<ModuleInfo | null>(null)
  const [pifPropRaw, setPifPropRaw] = useState('')
  const [userConfig, setUserConfig] = useState<UserConfigData>(createEmptyUserConfig)
  const [scriptOnly, setScriptOnly] = useState(false)
  const [securityPatch, setSecurityPatch] = useState({ supported: false, enabled: false })
  const [devices, setDevices] = useState<DeviceInfo[]>([])
  const [selectedDevice, setSelectedDevice] = useState<DeviceInfo | null>(null)
  const [deviceListError, setDeviceListError] = useState(false)
  const [installedPkgSet, setInstalledPkgSet] = useState<Set<string> | null>(() =>
    getInstalledPackageSet(),
  )

  const devicesLoadedRef = useRef(false)
  const devicesLoadingRef = useRef(false)
  const initialModelRef = useRef<string | null>(null)

  const refreshModuleInfo = useCallback(async () => {
    try {
      const info = await Cli.loadModuleInfo()
      setModuleInfo((prev) =>
        prev &&
        prev.version === info.version &&
        prev.versionCode === info.versionCode &&
        prev.description === info.description
          ? prev
          : info,
      )
    } catch {
      /* ignore */
    }
  }, [])

  const refreshPifProp = useCallback(async () => {
    try {
      const raw = await PifConfigService.readPifPropRaw()
      setPifPropRaw(raw)
      const map = parsePifPropMap(raw)
      if (map.MODEL) {
        initialModelRef.current = map.MODEL
      }
    } catch {
      /* ignore */
    }
  }, [])

  const refreshUserConfig = useCallback(async () => {
    try {
      const cfg = await PifConfigService.readUserConfig()
      setUserConfig(cfg)
    } catch {
      /* ignore */
    }
  }, [])

  const refreshSecurityPatch = useCallback(async () => {
    try {
      const tsDir = await file.isDirectory('/data/adb/modules/tricky_store')
      const tsDisabled = await file.exist('/data/adb/modules/tricky_store/disable')
      const supported = tsDir && !tsDisabled
      const enabled = supported && (await file.exist(SYNC_SECURITY_PATCH_FLAG))
      setSecurityPatch({ supported, enabled })
      if (!supported) {
        await file.delete(SYNC_SECURITY_PATCH_FLAG).catch(() => {})
      }
    } catch {
      /* ignore */
    }
  }, [])

  const ensureDevicesLoaded = useCallback(() => {
    if (devicesLoadedRef.current || devicesLoadingRef.current) return
    devicesLoadingRef.current = true
    setDeviceListError(false)
    UpdateService.fetchDeviceList()
      .then((devs) => {
        setDevices(devs)
        if (devs.length === 0) {
          setDeviceListError(true)
        } else {
          devicesLoadedRef.current = true
          const model = initialModelRef.current
          if (model) {
            const match = devs.find((d) => d.model === model || d.product === model)
            if (match) setSelectedDevice(match)
          }
        }
      })
      .catch(() => {
        setDeviceListError(true)
      })
      .finally(() => {
        devicesLoadingRef.current = false
      })
  }, [])

  // Initial startup load & non-blocking health checks
  useEffect(() => {
    let active = true

    const init = async () => {
      await i18n.loadTranslations()
      if (!active) return

      const [info, propRaw, cfg] = await Promise.all([
        Cli.loadModuleInfo().catch(() => null),
        PifConfigService.readPifPropRaw().catch(() => ''),
        PifConfigService.readUserConfig().catch(createEmptyUserConfig),
      ])
      if (!active) return

      setModuleInfo(info)
      setPifPropRaw(propRaw)
      setUserConfig(cfg)

      const propMap = parsePifPropMap(propRaw)
      if (propMap.MODEL) {
        initialModelRef.current = propMap.MODEL
      }

      // Parallel background loads
      refreshSecurityPatch()
      file
        .exist(SCRIPT_ONLY_FLAG)
        .then((so) => active && setScriptOnly(so))
        .catch(() => {})

      loadInstalledApps()
        .then(() => {
          if (active) setInstalledPkgSet(getInstalledPackageSet())
        })
        .catch(() => {})

      // Startup warnings via snackbar
      const warnings: string[] = []
      try {
        const selinux = await Cli.checkSELinux()
        if (selinux === 'Permissive') {
          warnings.push(i18n.t('output_selinux_permissive', 'SELinux status is permissive.'))
        }
      } catch {
        /* ignore */
      }

      try {
        const outdated = await Cli.checkPropDate()
        if (outdated === 'outdated') {
          warnings.push(
            i18n.t(
              'output_oudated_pif_prop',
              'pif.prop is likely outdated, consider fetching once to update it.',
            ),
          )
        }
      } catch {
        /* ignore */
      }

      if (active && warnings.length > 0) {
        snackbar.show(warnings.join('\n'), false, 5000)
      }
    }

    init()
    return () => {
      active = false
    }
  }, [refreshSecurityPatch, snackbar])

  const handleToggleScriptOnly = useCallback(
    async (enabled: boolean) => {
      try {
        await PifConfigService.ensureConfigDir()
        if (enabled) {
          await file.createFile(SCRIPT_ONLY_FLAG)
        } else {
          await file.delete(SCRIPT_ONLY_FLAG)
        }
        const actual = await file.exist(SCRIPT_ONLY_FLAG)
        setScriptOnly(actual)
        snackbar.show(
          actual
            ? i18n.t('output_script_only_enabled', 'Script only mode enabled')
            : i18n.t('output_script_only_disabled', 'Script only mode disabled'),
          true,
        )
      } catch {
        snackbar.show(i18n.t('output_error_save_failed', 'Failed to save configuration'), false)
      }
    },
    [snackbar],
  )

  const handleToggleSecurityPatch = useCallback(
    async (enabled: boolean) => {
      try {
        await Cli.toggleAutoSecurityPatch(enabled)
        const actual = await file.exist(SYNC_SECURITY_PATCH_FLAG)
        setSecurityPatch((prev) => ({ ...prev, enabled: actual }))
        snackbar.show(
          actual
            ? i18n.t('output_sync_security_patch_enabled', 'Sync security patch enabled')
            : i18n.t('output_sync_security_patch_disabled', 'Sync security patch disabled'),
          true,
        )
      } catch {
        snackbar.show(i18n.t('output_error_save_failed', 'Failed to save configuration'), false)
      }
    },
    [snackbar],
  )

  const handleSaveUserConfig = useCallback(
    async (next: UserConfigData): Promise<boolean> => {
      try {
        await PifConfigService.writeUserConfig(next)
        setUserConfig(next)
        return true
      } catch {
        snackbar.show(i18n.t('output_error_save_failed', 'Failed to save configuration'), false)
        return false
      }
    },
    [snackbar],
  )

  const handleResetUserConfig = useCallback(async (): Promise<boolean> => {
    try {
      const fresh = await PifConfigService.resetUserConfig()
      setUserConfig(fresh)
      return true
    } catch {
      return false
    }
  }, [])

  const handleTerminalTaskComplete = useCallback(
    async (task: TerminalTask) => {
      if (task.kind === 'fetch-github' || task.kind === 'fetch-autopif') {
        await Promise.all([refreshPifProp(), refreshSecurityPatch()])
      }
    },
    [refreshPifProp, refreshSecurityPatch],
  )

  const handleSaveLogs = useCallback(
    async (lines: OutputLine[]) => {
      const text = lines.map((l) => l.content).join('\n').trim()
      if (!text) return
      const filename = `pif_log_${new Date().toISOString().replace(/[:.]/g, '-')}.txt`
      try {
        const saved = await PifConfigService.exportTextFile(filename, text)
        snackbar.show(i18n.t('snackbar_export_success', 'Exported {}', saved), true)
      } catch {
        snackbar.show(i18n.t('snackbar_export_failed', 'Failed to export {}', filename), false)
      }
    },
    [snackbar],
  )

  const logsAction: TerminalAction = {
    label: t('terminal_save_log', 'Save log'),
    icon: <Download slot="icon" />,
    onClick: handleSaveLogs,
  }

  let page: React.ReactNode
  if (route.name === 'global') {
    page = (
      <GlobalConfigPage
        pifPropRaw={pifPropRaw}
        onRefreshPifProp={refreshPifProp}
        securityPatch={securityPatch}
        onToggleSecurityPatch={handleToggleSecurityPatch}
        devices={devices}
        selectedDevice={selectedDevice}
        deviceListError={deviceListError}
        onDeviceSelect={setSelectedDevice}
        onEnsureDevicesLoaded={ensureDevicesLoaded}
      />
    )
  } else if (route.name === 'custom') {
    page = (
      <CustomConfigPage
        userConfig={userConfig}
        installedPkgSet={installedPkgSet}
        onSaveUserConfig={handleSaveUserConfig}
        onRefreshUserConfig={refreshUserConfig}
        onResetUserConfig={handleResetUserConfig}
      />
    )
  } else if (route.name === 'terminal') {
    page = (
      <TerminalPage
        title={route.title}
        task={route.task}
        action={route.task.kind === 'logs' ? logsAction : undefined}
        onTaskComplete={handleTerminalTaskComplete}
      />
    )
  } else {
    page = (
      <HomePage
        moduleInfo={moduleInfo}
        onRefreshModuleInfo={refreshModuleInfo}
        scriptOnly={scriptOnly}
        onToggleScriptOnly={handleToggleScriptOnly}
      />
    )
  }

  const transitionClass =
    direction === 'forward'
      ? 'page-enter-forward'
      : direction === 'back'
        ? 'page-enter-back'
        : ''

  return (
    <div key={routeKey} className={`page-transition ${transitionClass}`}>
      {page}
    </div>
  )
}

export default function App() {
  return (
    <SnackbarProvider>
      <NavigationProvider>
        <AppContent />
      </NavigationProvider>
    </SnackbarProvider>
  )
}
