import { useCallback, useEffect, useId, useMemo, useRef, useState, type InputEvent, type KeyboardEvent } from 'react'
import { isKsuWebui } from 'kernelsu-alt'
import type { MdDialog, MdMenu, MdOutlinedTextField } from '@material/web/all'
import { LOCAL_STORAGE_SHOW_SYSTEM_APPS_KEY } from '../../constant'
import { setupDialogAnimation } from '../../hooks/useDialogAnimation'
import { useI18n } from '../../hooks/useI18n'
import { useNavigation } from '../../hooks/useNavigation'
import { loadInstalledApps } from '../../lib/AppLoader'
import { isValidTargetName } from '../../lib/PifConfig'
import type { InstalledApp } from '../../types'
import { Android, Check, MoreVert } from '../Icon'
import SegmentedListItem from '../SegmentedListItem'

interface AppPickerDialogProps {
  open: boolean
  configuredPackages: string[]
  onSelectTarget: (targetName: string) => void
  onClose: () => void
}

const DIALOG_KEY = 'dialog-app-picker'

function getSavedShowSystemApps(): boolean {
  try {
    return localStorage.getItem(LOCAL_STORAGE_SHOW_SYSTEM_APPS_KEY) !== 'false'
  } catch {
    return true
  }
}

export default function AppPickerDialog({
  open,
  configuredPackages,
  onSelectTarget,
  onClose,
}: AppPickerDialogProps) {
  const dialogRef = useRef<MdDialog | null>(null)
  const menuRef = useRef<MdMenu | null>(null)
  const menuAnchorId = useId()
  const listContainerRef = useRef<HTMLDivElement | null>(null)
  const searchFieldRef = useRef<MdOutlinedTextField | null>(null)
  const observerRef = useRef<IntersectionObserver | null>(null)
  const iconNodesRef = useRef(new Map<string, HTMLImageElement>())

  const { pushDialog, consumeDialog } = useNavigation()
  const onCloseRef = useRef(onClose)
  onCloseRef.current = onClose

  const [query, setQuery] = useState('')
  const [apps, setApps] = useState<InstalledApp[]>([])
  const [loading, setLoading] = useState(false)
  const [submitError, setSubmitError] = useState(false)
  const [failedIcons, setFailedIcons] = useState<Set<string>>(() => new Set())
  const [showSystemApps, setShowSystemApps] = useState<boolean>(getSavedShowSystemApps)

  const ksuEnv = isKsuWebui()
  const configuredSet = useMemo(() => new Set(configuredPackages), [configuredPackages])

  useEffect(() => {
    const el = dialogRef.current
    if (!el) return
    setupDialogAnimation(el)
    const handleClose = () => {
      if (menuRef.current) menuRef.current.open = false
      consumeDialog(DIALOG_KEY)
    }
    const handleClosed = () => {
      onCloseRef.current()
    }
    el.addEventListener('close', handleClose)
    el.addEventListener('closed', handleClosed)
    return () => {
      el.removeEventListener('close', handleClose)
      el.removeEventListener('closed', handleClosed)
      document.body.style.overflow = ''
    }
  }, [consumeDialog])

  useEffect(() => {
    const el = dialogRef.current
    if (!el) return
    if (open && !el.open) {
      setQuery('')
      setSubmitError(false)
      el.show()
      pushDialog(DIALOG_KEY, () => el.close())

      setLoading(true)
      loadInstalledApps()
        .then((loaded) => setApps(loaded))
        .catch(() => setApps([]))
        .finally(() => setLoading(false))
    } else if (!open && el.open) {
      if (menuRef.current) menuRef.current.open = false
      el.close()
    }
  }, [open, pushDialog])

  const trimmed = query.trim()
  const alreadyConfigured = Boolean(trimmed && configuredSet.has(trimmed))
  const validTarget = Boolean(trimmed && isValidTargetName(trimmed) && !alreadyConfigured)

  const filteredApps = useMemo(() => {
    const q = trimmed.toLowerCase()
    return apps.filter((a) => {
      if (!showSystemApps && a.isSystem) return false
      if (!q) return true
      return a.packageName.toLowerCase().includes(q) || a.appName.toLowerCase().includes(q)
    })
  }, [apps, trimmed, showSystemApps])

  // Single IntersectionObserver for lazy ksu://icon/ loading inside the scrollable list
  useEffect(() => {
    if (!open || !ksuEnv) return
    const root = listContainerRef.current
    if (!root) return

    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (!entry.isIntersecting) continue
          const img = entry.target as HTMLImageElement
          const pkg = img.dataset.pkg
          if (pkg && !img.dataset.loaded) {
            img.dataset.loaded = '1'
            img.src = `ksu://icon/${pkg}`
          }
          observer.unobserve(img)
        }
      },
      { root, rootMargin: '120px' },
    )
    observerRef.current = observer

    for (const img of iconNodesRef.current.values()) {
      if (!img.dataset.loaded) {
        observer.observe(img)
      }
    }

    return () => {
      observer.disconnect()
      observerRef.current = null
    }
  }, [open, ksuEnv, filteredApps])

  const registerIconRef = useCallback((pkg: string, img: HTMLImageElement | null) => {
    if (img) {
      iconNodesRef.current.set(pkg, img)
      if (!img.dataset.loaded && observerRef.current) {
        observerRef.current.observe(img)
      }
    } else {
      const prev = iconNodesRef.current.get(pkg)
      if (prev && observerRef.current) {
        observerRef.current.unobserve(prev)
      }
      iconNodesRef.current.delete(pkg)
    }
  }, [])

  const handleAdd = useCallback(() => {
    if (!trimmed) return
    if (!isValidTargetName(trimmed) || configuredSet.has(trimmed)) {
      setSubmitError(true)
      return
    }
    dialogRef.current?.close()
    onSelectTarget(trimmed)
  }, [trimmed, configuredSet, onSelectTarget])

  const handleSearchInput = (e: InputEvent<MdOutlinedTextField>) => {
    setQuery(e.currentTarget.value)
    setSubmitError(false)
  }

  const handleSearchKeyDown = (e: KeyboardEvent<MdOutlinedTextField>) => {
    if (e.key === 'Enter') {
      e.preventDefault()
      handleAdd()
    }
  }

  const handlePickInstalledApp = (pkg: string) => {
    setQuery(pkg)
    setSubmitError(false)
    searchFieldRef.current?.focus()
  }

  const toggleMenu = () => {
    const menu = menuRef.current
    if (!menu) return
    menu.open = !menu.open
  }

  const handleToggleShowSystemApps = () => {
    if (menuRef.current) menuRef.current.open = false
    setShowSystemApps((prev) => {
      const next = !prev
      try {
        localStorage.setItem(LOCAL_STORAGE_SHOW_SYSTEM_APPS_KEY, String(next))
      } catch { /* ignore storage failure */ }
      return next
    })
  }

  const { t } = useI18n()

  const errorText = alreadyConfigured
    ? t('app_picker_already_configured', 'Already configured')
    : submitError && trimmed && !isValidTargetName(trimmed)
      ? t('app_picker_invalid_name', 'Invalid package or process name')
      : ''

  return (
    <md-dialog
      ref={dialogRef}
      className="w-[calc(100%-32px)] max-w-180"
    >
      <div slot="headline" className="justify-between">
        <span className="min-w-0 truncate">{t('app_picker_title', 'Configure new app')}</span>
        <div className="relative flex items-center shrink-0 -me-2 -my-1">
          <md-icon-button id={menuAnchorId} type="button" onClick={toggleMenu}>
            <md-icon>
              <MoreVert />
            </md-icon>
          </md-icon-button>
          <md-menu
            ref={menuRef}
            anchor={menuAnchorId}
            positioning="popover"
            anchor-corner="end-end"
            menu-corner="start-end"
            className="expressive-menu"
          >
            <md-menu-item
              className="expressive-menu-item"
              selected={showSystemApps}
              onClick={handleToggleShowSystemApps}
            >
              {showSystemApps && (
                <md-icon slot="start">
                  <Check />
                </md-icon>
              )}
              <div slot="headline" className="whitespace-nowrap">
                {t('app_picker_show_system', 'Show system apps')}
              </div>
            </md-menu-item>
          </md-menu>
        </div>
      </div>
      <div slot="content" className="flex flex-col gap-3">
        <md-outlined-text-field
          ref={searchFieldRef}
          label={t('app_picker_search_label', 'Package or process name')}
          placeholder="com.google.android.gms.unstable"
          error={Boolean(errorText)}
          error-text={errorText}
          value={query}
          onInput={handleSearchInput}
          onKeyDown={handleSearchKeyDown}
          className="w-full shrink-0"
        />

        <div
          ref={listContainerRef}
          className="max-h-[45vh] min-h-40 overflow-y-auto rounded-2xl"
          style={{ scrollbarWidth: 'thin' }}
        >
          {loading ? (
            <div className="py-8 flex flex-col items-center justify-center gap-2 text-sm text-on-surface-variant">
              <md-circular-progress indeterminate style={{ '--md-circular-progress-size': '28px' } as React.CSSProperties} />
              <span>{t('app_picker_loading', 'Loading apps...')}</span>
            </div>
          ) : filteredApps.length === 0 ? (
            <div className="py-8 text-center text-sm text-on-surface-variant">
              {t('app_picker_empty', 'No matching installed apps')}
            </div>
          ) : (
            <div className="segmented-list-item-group">
              {filteredApps.map((app) => {
                const isAdded = configuredSet.has(app.packageName)
                const iconFailed = !ksuEnv || failedIcons.has(app.packageName)

                return (
                  <SegmentedListItem
                    key={app.packageName}
                    className="bg-surface-container-low! min-h-14 py-2"
                    onClick={() => handlePickInstalledApp(app.packageName)}
                    leading={
                      <div className="w-9 h-9 rounded-lg bg-surface-bright flex items-center justify-center overflow-hidden shrink-0">
                        {iconFailed ? (
                          <Android className="w-6 h-6 fill-on-surface-variant" />
                        ) : (
                          <img
                            ref={(img) => registerIconRef(app.packageName, img)}
                            data-pkg={app.packageName}
                            alt=""
                            className="w-full h-full object-contain"
                            onError={() => {
                              setFailedIcons((prev) => {
                                const next = new Set(prev)
                                next.add(app.packageName)
                                return next
                              })
                            }}
                          />
                        )}
                      </div>
                    }
                    supportingText={<span className="truncate block">{app.packageName}</span>}
                    trailing={
                      isAdded ? (
                        <md-checkbox
                          checked
                          disabled
                          style={{ pointerEvents: 'none' }}
                        />
                      ) : undefined
                    }
                  >
                    <span className="truncate font-medium">{app.appName}</span>
                  </SegmentedListItem>
                )
              })}
            </div>
          )}
        </div>
      </div>
      <div slot="actions" className="flex flex-row gap-2">
        <md-text-button
          type="button"
          className="me-auto!"
          onClick={() => dialogRef.current?.close()}
        >
          {t('dialog_cancel', 'Cancel')}
        </md-text-button>
        <md-filled-button
          type="button"
          disabled={!validTarget}
          onClick={handleAdd}
        >
          {t('dialog_add', 'Add')}
        </md-filled-button>
      </div>
    </md-dialog>
  )
}
