import { useEffect, useState } from 'react'
import { Download } from '../components/Icon'
import ImportExportMenu from '../components/ImportExportMenu'
import Layout from '../components/Layout'
import { useSnackbar } from '../components/Snackbar'
import SwitchItem from '../components/SwitchItem'
import TopAppBar from '../components/TopAppBar'
import FetchDialog from '../components/dialog/FetchDialog'
import { useI18n } from '../hooks/useI18n'
import { useNavigation } from '../hooks/useNavigation'
import { parsePifPropMap, PifConfigService } from '../lib/PifConfig'
import type { DeviceInfo } from '../types'

interface GlobalConfigPageProps {
  pifPropRaw: string
  onRefreshPifProp: () => Promise<void>
  securityPatch: { supported: boolean; enabled: boolean }
  onToggleSecurityPatch: (enabled: boolean) => void | Promise<void>
  devices: DeviceInfo[]
  selectedDevice: DeviceInfo | null
  deviceListError: boolean
  onDeviceSelect: (device: DeviceInfo | null) => void
  onEnsureDevicesLoaded: () => void
}

export default function GlobalConfigPage({
  pifPropRaw,
  onRefreshPifProp,
  securityPatch,
  onToggleSecurityPatch,
  devices,
  selectedDevice,
  deviceListError,
  onDeviceSelect,
  onEnsureDevicesLoaded,
}: GlobalConfigPageProps) {
  const { navigate, goBack } = useNavigation()
  const snackbar = useSnackbar()
  const [fetchOpen, setFetchOpen] = useState(false)

  useEffect(() => {
    onRefreshPifProp().catch(() => {})
  }, [onRefreshPifProp])

  const { t } = useI18n()

  const handleOpenFetch = () => {
    onEnsureDevicesLoaded()
    setFetchOpen(true)
  }

  const handleImport = async (content: string) => {
    const trimmed = content.trim()
    const parsed = parsePifPropMap(trimmed)
    if (!trimmed || Object.keys(parsed).length === 0) {
      snackbar.show(t('snackbar_import_failed', 'Failed to import {}', 'pif.prop'), false)
      return
    }
    try {
      await PifConfigService.writePifPropRaw(trimmed)
      await onRefreshPifProp()
      snackbar.show(t('snackbar_import_success', 'Imported {} successfully', 'pif.prop'), true)
    } catch {
      snackbar.show(t('snackbar_import_failed', 'Failed to import {}', 'pif.prop'), false)
    }
  }

  const handleExport = async () => {
    if (!pifPropRaw.trim()) {
      snackbar.show(t('snackbar_export_failed', 'Failed to export {}', 'pif.prop'), false)
      return
    }
    try {
      const dst = await PifConfigService.exportTextFile('pif.prop', pifPropRaw)
      snackbar.show(t('snackbar_export_success', 'Exported to {}', dst), true)
    } catch {
      snackbar.show(t('snackbar_export_failed', 'Failed to export {}', 'pif.prop'), false)
    }
  }

  const handleSelectGithub = (product: string) => {
    setFetchOpen(false)
    navigate({
      name: 'terminal',
      title: t('terminal_title_fetch', 'Fetch pif.prop'),
      task: { kind: 'fetch-github', product },
    })
  }

  const handleSelectAutopif = (model?: string | null, product?: string | null) => {
    setFetchOpen(false)
    navigate({
      name: 'terminal',
      title: t('terminal_title_autopif', 'Autopif'),
      task: { kind: 'fetch-autopif', model, product },
    })
  }

  return (
    <Layout
      header={
        <TopAppBar
          title={t('home_global_config', 'Global configuration')}
          showBack
          onBack={goBack}
          trailing={
            <ImportExportMenu
              onImport={handleImport}
              onExport={handleExport}
              exportDisabled={!pifPropRaw.trim()}
            />
          }
        />
      }
    >
      {/* Fixed-height scrollable pif.prop preview */}
      <div className="shrink-0 overflow-auto rounded-2xl bg-surface-container-lowest p-4 font-mono text-xs leading-relaxed whitespace-pre select-text">
        {pifPropRaw ? (
          <div dir="ltr" className="text-on-surface text-left">
            {pifPropRaw}
          </div>
        ) : (
          <span className="text-on-surface-variant">
            {t('global_pif_empty', 'No pif.prop found. Tap Fetch or Import to create one.')}
          </span>
        )}
      </div>

      {/* Full-width Fetch button */}
      <md-filled-button type="button" className="w-full" onClick={handleOpenFetch}>
        <Download slot="icon" />
        {t('action_fetch', 'Fetch')}
      </md-filled-button>

      {/* Security patch sync */}
      <div className="segmented-list-item-group">
        <SwitchItem
          label={t('action_auto_security_patch', 'Sync security patch')}
          selected={securityPatch.enabled}
          disabled={!securityPatch.supported}
          onChange={onToggleSecurityPatch}
          className="py-4"
        />
      </div>

      <FetchDialog
        open={fetchOpen}
        devices={devices}
        selectedDevice={selectedDevice}
        error={deviceListError}
        onDeviceSelect={onDeviceSelect}
        onSelectGithub={handleSelectGithub}
        onSelectAutopif={handleSelectAutopif}
        onClose={() => setFetchOpen(false)}
      />
    </Layout>
  )
}
