import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { isKsuWebui } from 'kernelsu-alt'
import ButtonGroup from '../components/ButtonGroup'
import Fab from '../components/Fab'
import { Add, Android, Delete, Refresh } from '../components/Icon'
import ImportExportMenu from '../components/ImportExportMenu'
import Layout from '../components/Layout'
import SegmentedListItem from '../components/SegmentedListItem'
import { useSnackbar } from '../components/Snackbar'
import SwitchItem from '../components/SwitchItem'
import TopAppBar from '../components/TopAppBar'
import AppConfigDialog, { getMasterLabel } from '../components/dialog/AppConfigDialog'
import AppPickerDialog from '../components/dialog/AppPickerDialog'
import ConfirmDialog from '../components/dialog/ConfirmDialog'
import GlobalOverrideDialog, {
  type GlobalOverrideEditingTarget,
} from '../components/dialog/GlobalOverrideDialog'
import { MASTER_CONFIG_TYPES } from '../constant'
import { useI18n } from '../hooks/useI18n'
import { useNavigation } from '../hooks/useNavigation'
import { parseUserConfig, PifConfigService, stringifyUserConfig } from '../lib/PifConfig'
import type { AppMasterEntry, GlobalConfigType, MasterConfigType, UserConfigData } from '../types'

interface CustomConfigPageProps {
  userConfig: UserConfigData
  installedPkgSet: Set<string> | null
  onSaveUserConfig: (next: UserConfigData) => Promise<boolean>
  onRefreshUserConfig: () => Promise<void>
  onResetUserConfig: () => Promise<boolean>
}

interface GlobalDialogState {
  open: boolean
  editing: GlobalOverrideEditingTarget | null
  initialValue: string
}

interface AppDialogState {
  open: boolean
  packageName: string
  editingMaster: MasterConfigType | null
  initialEntry: AppMasterEntry | null
  existingMasters: MasterConfigType[]
}

export default function CustomConfigPage({
  userConfig,
  installedPkgSet,
  onSaveUserConfig,
  onRefreshUserConfig,
  onResetUserConfig,
}: CustomConfigPageProps) {
  const { goBack } = useNavigation()
  const snackbar = useSnackbar()
  const ksuEnv = isKsuWebui()

  const [failedIcons, setFailedIcons] = useState<Set<string>>(() => new Set())

  const [globalDialog, setGlobalDialog] = useState<GlobalDialogState>({
    open: false,
    editing: null,
    initialValue: '',
  })

  const [appDialog, setAppDialog] = useState<AppDialogState>({
    open: false,
    packageName: '',
    editingMaster: null,
    initialEntry: null,
    existingMasters: [],
  })

  const [appPickerOpen, setAppPickerOpen] = useState(false)
  const pendingNewTargetRef = useRef<string | null>(null)

  const [removeAppTarget, setRemoveAppTarget] = useState<string | null>(null)
  const [resetConfirmOpen, setResetConfirmOpen] = useState(false)

  useEffect(() => {
    onRefreshUserConfig().catch(() => {})
  }, [onRefreshUserConfig])

  const { t } = useI18n()

  const globalEntries = useMemo(
    () => [
      ...Object.entries(userConfig.globals.BUILD).map(([key, value]) => ({
        type: 'BUILD' as const,
        key,
        value,
      })),
      ...Object.entries(userConfig.globals.PROP).map(([key, value]) => ({
        type: 'PROP' as const,
        key,
        value,
      })),
    ],
    [userConfig.globals],
  )
  const globalBuildKeys = useMemo(
    () => Object.keys(userConfig.globals.BUILD),
    [userConfig.globals.BUILD],
  )
  const globalPropKeys = useMemo(
    () => Object.keys(userConfig.globals.PROP),
    [userConfig.globals.PROP],
  )

  const configuredPackages = useMemo(
    () => userConfig.apps.map((a) => a.packageName),
    [userConfig.apps],
  )

  // Import / Export pif.config.prop
  const handleImport = async (content: string) => {
    const trimmed = content.trim()
    if (!trimmed) {
      snackbar.show(t('snackbar_import_failed', 'Failed to import {}', 'pif.config.prop'), false)
      return
    }
    try {
      const parsed = parseUserConfig(trimmed)
      const hasGlobals =
        Object.keys(parsed.globals.BUILD).length > 0 ||
        Object.keys(parsed.globals.PROP).length > 0
      if (!hasGlobals && parsed.apps.length === 0) {
        snackbar.show(t('snackbar_import_failed', 'Failed to import {}', 'pif.config.prop'), false)
        return
      }
      await PifConfigService.writeUserConfigRaw(trimmed)
      await onRefreshUserConfig()
      snackbar.show(t('snackbar_import_success', 'Imported {} successfully', 'pif.config.prop'), true)
    } catch {
      snackbar.show(t('snackbar_import_failed', 'Failed to import {}', 'pif.config.prop'), false)
    }
  }

  const handleExport = async () => {
    try {
      const serialized = stringifyUserConfig(userConfig)
      const dst = await PifConfigService.exportTextFile('pif.config.prop', serialized)
      snackbar.show(t('snackbar_export_success', 'Exported to {}', dst), true)
    } catch {
      snackbar.show(t('snackbar_export_failed', 'Failed to export {}', 'pif.config.prop'), false)
    }
  }

  // Global override handlers
  const handleSaveGlobalOverride = async (
    type: GlobalConfigType,
    key: string,
    value: string,
    previous: GlobalOverrideEditingTarget | null,
  ) => {
    const nextGlobals = {
      BUILD: { ...userConfig.globals.BUILD },
      PROP: { ...userConfig.globals.PROP },
    }
    if (previous && (previous.type !== type || previous.key !== key)) {
      delete nextGlobals[previous.type][previous.key]
    }
    nextGlobals[type][key] = value
    await onSaveUserConfig({ ...userConfig, globals: nextGlobals })
  }

  const handleRemoveGlobalOverride = async (target: GlobalOverrideEditingTarget) => {
    const nextGlobals = {
      BUILD: { ...userConfig.globals.BUILD },
      PROP: { ...userConfig.globals.PROP },
    }
    delete nextGlobals[target.type][target.key]
    await onSaveUserConfig({ ...userConfig, globals: nextGlobals })
  }

  // Per-app master toggle
  const handleToggleMaster = async (
    packageName: string,
    master: MasterConfigType,
    enabled: boolean,
  ) => {
    const nextApps = userConfig.apps.map((app) => {
      if (app.packageName !== packageName) return app
      const existing = app.masters[master]
      if (!existing) return app
      return {
        ...app,
        masters: {
          ...app.masters,
          [master]: { ...existing, enabled },
        },
      }
    })
    await onSaveUserConfig({ ...userConfig, apps: nextApps })
  }

  // Open AppConfigDialog for adding or editing a master config
  const openAppConfigDialog = useCallback(
    (packageName: string, editingMaster: MasterConfigType | null) => {
      const app = userConfig.apps.find((a) => a.packageName === packageName)
      const existingMasters = app
        ? MASTER_CONFIG_TYPES.filter((m) => Boolean(app.masters[m]))
        : []
      const initialEntry = editingMaster && app ? app.masters[editingMaster] ?? null : null
      setAppDialog({
        open: true,
        packageName,
        editingMaster,
        initialEntry,
        existingMasters,
      })
    },
    [userConfig.apps],
  )

  const handleSaveAppMaster = async (master: MasterConfigType, entry: AppMasterEntry) => {
    const pkg = appDialog.packageName
    const exists = userConfig.apps.some((a) => a.packageName === pkg)
    const nextApps = exists
      ? userConfig.apps.map((app) =>
          app.packageName === pkg
            ? { ...app, masters: { ...app.masters, [master]: entry } }
            : app,
        )
      : [...userConfig.apps, { packageName: pkg, masters: { [master]: entry } }]

    await onSaveUserConfig({ ...userConfig, apps: nextApps })
  }

  const handleRemoveAppMaster = async (master: MasterConfigType) => {
    const pkg = appDialog.packageName
    const nextApps = userConfig.apps
      .map((app) => {
        if (app.packageName !== pkg) return app
        const nextMasters = { ...app.masters }
        delete nextMasters[master]
        return { ...app, masters: nextMasters }
      })
      .filter((app) => Object.keys(app.masters).length > 0)

    await onSaveUserConfig({ ...userConfig, apps: nextApps })
  }

  const handleConfirmRemoveApp = async () => {
    if (!removeAppTarget) return
    const target = removeAppTarget
    const nextApps = userConfig.apps.filter((a) => a.packageName !== target)
    await onSaveUserConfig({ ...userConfig, apps: nextApps })
  }

  // App picker -> open AppConfigDialog once picker closes cleanly
  const handleAppPicked = (targetName: string) => {
    pendingNewTargetRef.current = targetName
  }

  const handleAppPickerClosed = () => {
    setAppPickerOpen(false)
    const pending = pendingNewTargetRef.current
    if (pending) {
      pendingNewTargetRef.current = null
      setTimeout(() => {
        openAppConfigDialog(pending, null)
      }, 0)
    }
  }

  const handleResetConfirm = async () => {
    const ok = await onResetUserConfig()
    if (ok) {
      snackbar.show(t('output_reset_config_success', 'Configuration reset to defaults'), true)
    } else {
      snackbar.show(t('output_error_reset_failed', 'Failed to reset configuration'), false)
    }
  }

  return (
    <>
    <Layout
      header={
        <TopAppBar
          title={t('home_custom_config', 'Custom configuration')}
          showBack
          onBack={goBack}
          trailing={<ImportExportMenu onImport={handleImport} onExport={handleExport} />}
        />
      }
    >
      {/* Global override section */}
      <div className="flex flex-col gap-2">
        <div className="text-sm font-medium text-primary ps-4">
          {t('custom_section_global', 'Global')}
        </div>

        {globalEntries.length > 0 ? (
          <div className="segmented-list-item-group">
            {globalEntries.map((entry) => (
              <SegmentedListItem
                key={`${entry.type}.${entry.key}`}
                onClick={() =>
                  setGlobalDialog({
                    open: true,
                    editing: { type: entry.type, key: entry.key },
                    initialValue: entry.value,
                  })
                }
                className="py-4"
                supportingText={<span className="font-mono">{entry.value}</span>}
              >
                <span
                  className={`text-[11px] font-semibold tracking-wide px-2 py-0.5 rounded-md shrink-0 ${
                    entry.type === 'BUILD'
                      ? 'bg-secondary-container text-on-secondary-container'
                      : 'bg-tertiary-container text-on-tertiary-container'
                  }`}
                >
                  {entry.type}
                </span>
                <span className="font-medium truncate">{entry.key}</span>
              </SegmentedListItem>
            ))}
          </div>
        ) : (
          <div className="text-xs text-on-surface-variant bg-surface-bright p-4 flex items-center rounded-2xl">
            {t('custom_empty_global', 'No custom global overrides configured.')}
          </div>
        )}

        <md-filled-button
          type="button"
          className="w-full"
          onClick={() =>
            setGlobalDialog({ open: true, editing: null, initialValue: '' })
          }
        >
          <Add slot="icon" />
          {t('custom_add_global_override', 'Add a global override')}
        </md-filled-button>
      </div>

      {/* Configured apps list */}
      {userConfig.apps.length === 0 ? (
        <div className="text-xs text-on-surface-variant px-1 pt-2">
          {t('custom_empty_apps', 'No apps configured yet.')}
        </div>
      ) : (
        <div className="flex flex-col gap-4 pt-1 pb-4">
          {userConfig.apps.map((app) => {
            const configuredMasters = MASTER_CONFIG_TYPES.filter((m) => Boolean(app.masters[m]))
            const allMastersAdded = configuredMasters.length >= MASTER_CONFIG_TYPES.length
            const isInstalledPkg = Boolean(installedPkgSet?.has(app.packageName))
            const showIcon = isInstalledPkg && !failedIcons.has(app.packageName)

            return (
              <div key={app.packageName} className="flex flex-col gap-2">
                {/* App header: icon only when packageName exists in pm.listPackages */}
                <div className="flex items-center gap-2 px-4">
                  {showIcon && (
                    ksuEnv ? (
                      <img
                        src={`ksu://icon/${app.packageName}`}
                        alt=""
                        className="w-6 h-6 rounded-md object-contain shrink-0"
                        onError={() => {
                          setFailedIcons((prev) => {
                            const next = new Set(prev)
                            next.add(app.packageName)
                            return next
                          })
                        }}
                      />
                    ) : (
                      <Android className="w-5 h-5 fill-on-surface-variant shrink-0" />
                    )
                  )}
                  <span className="text-sm font-medium text-on-surface-variant truncate">
                    {app.packageName}
                  </span>
                </div>

                {/* Master switches group */}
                <div className="segmented-list-item-group">
                  {configuredMasters.map((master) => {
                    const entry = app.masters[master]!
                    const subEntries =master === 'BUILD' || master === 'PROP' ? Object.entries(entry.subEntries) : []

                    return (
                      <SwitchItem
                        key={master}
                        label={getMasterLabel(master, t)}
                        selected={entry.enabled}
                        supportingText={
                          subEntries.length > 0 ? (
                            <div className="flex flex-col gap-0.5 mt-0.5">
                              {subEntries.map(([sk, sv]) => (
                                <div
                                  key={sk}
                                  className="text-xs leading-snug text-on-surface-variant font-mono truncate"
                                >
                                  {sk}={sv}
                                </div>
                              ))}
                            </div>
                          ) : undefined
                        }
                        onChange={(enabled) => handleToggleMaster(app.packageName, master, enabled)}
                        onContextMenu={() => openAppConfigDialog(app.packageName, master)}
                        className="py-4"
                      />
                    )
                  })}
                </div>

                {/* Expressive connected ButtonGroup: + Add config | Remove */}
                <ButtonGroup
                  items={[
                    {
                      key: 'add-config',
                      label: t('custom_add_config', 'Add config'),
                      variant: 'filled',
                      disabled: allMastersAdded,
                      icon: <Add className="w-4.5 h-4.5" />,
                      onClick: () => openAppConfigDialog(app.packageName, null),
                    },
                    {
                      key: 'remove-app',
                      label: t('custom_remove', 'Remove'),
                      variant: 'danger',
                      icon: <Delete className="w-4.5 h-4.5" />,
                      onClick: () => setRemoveAppTarget(app.packageName),
                    },
                  ]}
                />
              </div>
            )
          })}
        </div>
      )}

      {/* Bottom full-width reset action */}
      <md-divider />
      <div className="flex flex-col gap-2.5 pt-4">
        <md-filled-tonal-button
          type="button"
          className="w-full"
          onClick={() => setResetConfirmOpen(true)}
          style={
            {
              '--md-filled-tonal-button-container-color': 'var(--md-sys-color-error)',
              '--md-filled-tonal-button-label-text-color': 'var(--md-sys-color-on-error)',
              '--md-filled-tonal-button-hover-label-text-color': 'var(--md-sys-color-on-error)',
              '--md-filled-tonal-button-focus-label-text-color': 'var(--md-sys-color-on-error)',
              '--md-filled-tonal-button-pressed-label-text-color': 'var(--md-sys-color-on-error)',
              '--md-filled-tonal-button-icon-color': 'var(--md-sys-color-on-error)',
              '--md-filled-tonal-button-hover-icon-color': 'var(--md-sys-color-on-error)',
              '--md-filled-tonal-button-focus-icon-color': 'var(--md-sys-color-on-error)',
              '--md-filled-tonal-button-pressed-icon-color': 'var(--md-sys-color-on-error)',
            } as React.CSSProperties
          }
        >
          <Refresh slot="icon" />
          {t('custom_reset_config', 'Reset configuration')}
        </md-filled-tonal-button>
      </div>

      {/* Dialogs */}
      <GlobalOverrideDialog
        open={globalDialog.open}
        editing={globalDialog.editing}
        initialValue={globalDialog.initialValue}
        existingBuildKeys={globalBuildKeys}
        existingPropKeys={globalPropKeys}
        onSave={handleSaveGlobalOverride}
        onRemove={handleRemoveGlobalOverride}
        onClose={() => setGlobalDialog((prev) => ({ ...prev, open: false }))}
      />

      <AppConfigDialog
        open={appDialog.open}
        packageName={appDialog.packageName}
        editingMaster={appDialog.editingMaster}
        initialEntry={appDialog.initialEntry}
        existingMasters={appDialog.existingMasters}
        onSave={handleSaveAppMaster}
        onRemove={handleRemoveAppMaster}
        onClose={() => setAppDialog((prev) => ({ ...prev, open: false }))}
      />

      <AppPickerDialog
        open={appPickerOpen}
        configuredPackages={configuredPackages}
        onSelectTarget={handleAppPicked}
        onClose={handleAppPickerClosed}
      />

      <ConfirmDialog
        open={Boolean(removeAppTarget)}
        dialogKey="dialog-confirm-remove-app"
        title={t('custom_remove_app_title', 'Remove app configuration?')}
        body={t('custom_remove_app_body', 'Remove all custom rules for {}?', removeAppTarget ?? '')}
        confirmLabel={t('custom_remove', 'Remove')}
        onConfirm={handleConfirmRemoveApp}
        onClose={() => setRemoveAppTarget(null)}
      />

      <ConfirmDialog
        open={resetConfirmOpen}
        dialogKey="dialog-confirm-reset"
        title={t('custom_reset_confirm_title', 'Reset configuration?')}
        body={t(
          'custom_reset_confirm_body',
          'This will replace pif.config.prop with the default configuration from GitHub. All custom global overrides and per-app rules will be lost.',
        )}
        confirmLabel={t('custom_reset_config', 'Reset configuration')}
        onConfirm={handleResetConfirm}
        onClose={() => setResetConfirmOpen(false)}
      />
    </Layout>

    <Fab
      variant="primary"
      label={t('custom_add_target', 'Add Target')}
      icon={<Add />}
      onClick={() => setAppPickerOpen(true)}
    />
    </>
  )
}
