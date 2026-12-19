import { useEffect, useMemo, useRef, useState, type InputEvent } from 'react'
import type { MdDialog, MdOutlinedTextField } from '@material/web/all'
import { BUILD_FIELDS, MASTER_CONFIG_TYPES } from '../../constant'
import { setupDialogAnimation } from '../../hooks/useDialogAnimation'
import { useI18n, type TranslateFn } from '../../hooks/useI18n'
import { useNavigation } from '../../hooks/useNavigation'
import type { AppMasterEntry, MasterConfigType } from '../../types'
import { Add, Delete } from '../Icon'
import SelectField from '../SelectField'

interface SubEntryRow {
  id: number
  key: string
  value: string
}

interface AppConfigDialogProps {
  open: boolean
  packageName: string
  editingMaster: MasterConfigType | null
  initialEntry: AppMasterEntry | null
  existingMasters: MasterConfigType[]
  onSave: (master: MasterConfigType, entry: AppMasterEntry) => void | Promise<void>
  onRemove?: (master: MasterConfigType) => void | Promise<void>
  onClose: () => void
}

const DIALOG_KEY = 'dialog-app-config'

let rowIdSeq = 0
function nextRowId(): number {
  rowIdSeq += 1
  return rowIdSeq
}

export function getMasterLabel(master: MasterConfigType, t: TranslateFn): string {
  switch (master) {
    case 'BUILD':
      return t('master_build', 'Spoof Build')
    case 'PROP':
      return t('master_prop', 'Spoof Prop')
    case 'PROVIDER':
      return t('master_provider', 'Spoof Provider')
    case 'SIGNATURE':
      return t('master_signature', 'Spoof Signature')
  }
}

export default function AppConfigDialog({
  open,
  packageName,
  editingMaster,
  initialEntry,
  existingMasters,
  onSave,
  onRemove,
  onClose,
}: AppConfigDialogProps) {
  const dialogRef = useRef<MdDialog | null>(null)
  const { pushDialog, consumeDialog } = useNavigation()
  const onCloseRef = useRef(onClose)
  onCloseRef.current = onClose

  const availableMasters = useMemo<MasterConfigType[]>(() => {
    if (editingMaster) return [editingMaster]
    const used = new Set(existingMasters)
    return MASTER_CONFIG_TYPES.filter((m) => !used.has(m))
  }, [editingMaster, existingMasters])

  const [master, setMaster] = useState<MasterConfigType>('BUILD')
  const [rows, setRows] = useState<SubEntryRow[]>([])

  useEffect(() => {
    const el = dialogRef.current
    if (!el) return
    setupDialogAnimation(el)
    const handleClose = () => {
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
      const initMaster = editingMaster ?? availableMasters[0] ?? 'BUILD'
      setMaster(initMaster)
      const subEntries = initialEntry?.subEntries ?? {}
      setRows(
        Object.entries(subEntries).map(([key, value]) => ({
          id: nextRowId(),
          key,
          value,
        })),
      )
      el.show()
      pushDialog(DIALOG_KEY, () => el.close())
    } else if (!open && el.open) {
      el.close()
    }
  }, [open, editingMaster, initialEntry, availableMasters, pushDialog])

  const supportsSubConfig = master === 'BUILD' || master === 'PROP'

  const handleMasterChange = (nextVal: string) => {
    const nextMaster = nextVal as MasterConfigType
    if (nextMaster === master) return
    setMaster(nextMaster)
    setRows([])
  }

  const usedBuildKeys = useMemo(
    () => new Set(rows.map((r) => r.key).filter(Boolean)),
    [rows],
  )

  const canAddEntry =
    master === 'PROP' ||
    (master === 'BUILD' && usedBuildKeys.size < BUILD_FIELDS.length)

  const handleAddRow = () => {
    if (!canAddEntry) return
    if (master === 'BUILD') {
      const firstUnused = BUILD_FIELDS.find((f) => !usedBuildKeys.has(f)) ?? ''
      setRows((prev) => [...prev, { id: nextRowId(), key: firstUnused, value: '' }])
    } else {
      setRows((prev) => [...prev, { id: nextRowId(), key: '', value: '' }])
    }
  }

  const handleUpdateRow = (id: number, patch: Partial<Pick<SubEntryRow, 'key' | 'value'>>) => {
    setRows((prev) => prev.map((r) => (r.id === id ? { ...r, ...patch } : r)))
  }

  const handleDeleteRow = (id: number) => {
    setRows((prev) => prev.filter((r) => r.id !== id))
  }

  const validation = useMemo(() => {
    if (!master) return { valid: false }
    if (!supportsSubConfig) return { valid: true }

    const seenKeys = new Set<string>()
    for (const row of rows) {
      const k = row.key.trim()
      const v = row.value.trim()
      if (!k || !v) return { valid: false }
      if (k.includes('=') || /\s/.test(k)) return { valid: false }
      if (seenKeys.has(k)) return { valid: false }
      seenKeys.add(k)
    }
    return { valid: true }
  }, [master, supportsSubConfig, rows])

  const handleConfirm = async () => {
    if (!validation.valid) return
    const subEntries: Record<string, string> = {}
    if (supportsSubConfig) {
      for (const row of rows) {
        const k = row.key.trim()
        const v = row.value.trim()
        if (k && v) subEntries[k] = v
      }
    }
    const entry: AppMasterEntry = {
      enabled: editingMaster && initialEntry ? initialEntry.enabled : true,
      subEntries,
    }
    dialogRef.current?.close()
    await onSave(master, entry)
  }

  const handleRemove = async () => {
    if (!editingMaster || !onRemove) return
    dialogRef.current?.close()
    await onRemove(editingMaster)
  }

  const { t } = useI18n()

  return (
    <md-dialog
      ref={dialogRef}
      className="w-[calc(100%-32px)] max-w-160"
    >
      <div slot="headline" className="break-all text-base font-medium leading-snug pb-4">
        {packageName}
      </div>
      <div slot="content" className="flex flex-col gap-4 pt-1">
        <SelectField
          label={t('dialog_master_config', 'Master configuration')}
          value={master}
          options={availableMasters.map((m) => ({ value: m, label: getMasterLabel(m, t) }))}
          disabled={Boolean(editingMaster) || availableMasters.length === 0}
          onChange={handleMasterChange}
        />

        {supportsSubConfig && (
          <>
          <md-divider />
          <div className="flex flex-col gap-3">
            <div className="text-sm font-medium text-on-surface-variant">
              {t('dialog_sub_config', 'Sub-configuration')}
            </div>

            {rows.map((row) => {
              const otherUsed = new Set(
                rows.filter((r) => r.id !== row.id).map((r) => r.key).filter(Boolean),
              )
              const buildFieldList: string[] = BUILD_FIELDS.filter(
                (f) => f === row.key || !otherUsed.has(f),
              )
              if (row.key && !buildFieldList.includes(row.key)) {
                buildFieldList.unshift(row.key)
              }
              const buildOptions = buildFieldList.map((f) => ({ value: f, label: f }))

              const isPropDuplicate =
                master === 'PROP' &&
                row.key.trim().length > 0 &&
                otherUsed.has(row.key.trim())
              const isPropBadChars =
                master === 'PROP' &&
                row.key.trim().length > 0 &&
                (row.key.includes('=') || /\s/.test(row.key.trim()))

              return (
                <div key={row.id} className="flex items-center gap-2 rounded-xl border border-outline-variant bg-surface-container-low p-3">
                  <div className="flex-1 min-w-0 flex flex-col gap-2.5">
                    {master === 'BUILD' ? (
                      <SelectField
                        label={t('dialog_key', 'Key')}
                        value={row.key}
                        options={buildOptions}
                        onChange={(val) => handleUpdateRow(row.id, { key: val })}
                      />
                    ) : (
                      <md-outlined-text-field
                        label={t('dialog_key', 'Key')}
                        placeholder="ro.product.model"
                        value={row.key}
                        error={isPropDuplicate || isPropBadChars}
                        onInput={(e: InputEvent<MdOutlinedTextField>) =>
                          handleUpdateRow(row.id, { key: e.currentTarget.value })
                        }
                        className="w-full"
                      />
                    )}
                    <md-outlined-text-field
                      label={t('dialog_value', 'Value')}
                      value={row.value}
                      onInput={(e: InputEvent<MdOutlinedTextField>) =>
                        handleUpdateRow(row.id, { value: e.currentTarget.value })
                      }
                      className="w-full"
                    />
                  </div>
                  <md-icon-button
                    type="button"
                    className="shrink-0"
                    aria-label={t('dialog_remove', 'Remove')}
                    onClick={() => handleDeleteRow(row.id)}
                    style={
                      {
                        '--md-icon-button-icon-color': 'var(--md-sys-color-error)',
                        '--md-icon-button-hover-icon-color': 'var(--md-sys-color-error)',
                        '--md-icon-button-focus-icon-color': 'var(--md-sys-color-error)',
                        '--md-icon-button-pressed-icon-color': 'var(--md-sys-color-error)',
                        '--md-icon-button-hover-state-layer-color': 'var(--md-sys-color-error)',
                        '--md-icon-button-pressed-state-layer-color': 'var(--md-sys-color-error)',
                      } as React.CSSProperties
                    }
                  >
                    <md-icon>
                      <Delete />
                    </md-icon>
                  </md-icon-button>
                </div>
              )
            })}

            <md-filled-tonal-button
              type="button"
              disabled={!canAddEntry}
              onClick={handleAddRow}
              className="w-full"
            >
              <Add slot="icon" />
              {t('dialog_add_entry', 'Add entry')}
            </md-filled-tonal-button>
          </div>
          </>
        )}
      </div>
      <div slot="actions" className="flex flex-row items-center gap-2">
        <md-text-button
          type="button"
          className="me-auto!"
          onClick={() => dialogRef.current?.close()}
        >
          {t('dialog_cancel', 'Cancel')}
        </md-text-button>
        {editingMaster && onRemove && (
          <md-text-button
            type="button"
            onClick={handleRemove}
            style={
              {
                '--md-text-button-label-text-color': 'var(--md-sys-color-error)',
                '--md-text-button-hover-label-text-color': 'var(--md-sys-color-error)',
                '--md-text-button-focus-label-text-color': 'var(--md-sys-color-error)',
                '--md-text-button-pressed-label-text-color': 'var(--md-sys-color-error)',
              } as React.CSSProperties
            }
          >
            {t('dialog_remove', 'Remove')}
          </md-text-button>
        )}
        <md-filled-button
          type="button"
          disabled={!validation.valid}
          onClick={handleConfirm}
        >
          {t('dialog_confirm', 'Confirm')}
        </md-filled-button>
      </div>
    </md-dialog>
  )
}
