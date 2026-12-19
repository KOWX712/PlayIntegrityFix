import { useEffect, useMemo, useRef, useState, type InputEvent, type KeyboardEvent } from 'react'
import type { MdDialog, MdOutlinedTextField } from '@material/web/all'
import { BUILD_FIELDS, GLOBAL_CONFIG_TYPES } from '../../constant'
import { setupDialogAnimation } from '../../hooks/useDialogAnimation'
import { useI18n } from '../../hooks/useI18n'
import { useNavigation } from '../../hooks/useNavigation'
import type { GlobalConfigType } from '../../types'
import SelectField from '../SelectField'
import { getMasterLabel } from './AppConfigDialog'

export interface GlobalOverrideEditingTarget {
  type: GlobalConfigType
  key: string
}

interface GlobalOverrideDialogProps {
  open: boolean
  editing: GlobalOverrideEditingTarget | null
  initialValue: string
  existingBuildKeys: string[]
  existingPropKeys: string[]
  onSave: (
    type: GlobalConfigType,
    key: string,
    value: string,
    previous: GlobalOverrideEditingTarget | null,
  ) => void | Promise<void>
  onRemove?: (target: GlobalOverrideEditingTarget) => void | Promise<void>
  onClose: () => void
}

const DIALOG_KEY = 'dialog-global-override'

export default function GlobalOverrideDialog({
  open,
  editing,
  initialValue,
  existingBuildKeys,
  existingPropKeys,
  onSave,
  onRemove,
  onClose,
}: GlobalOverrideDialogProps) {
  const dialogRef = useRef<MdDialog | null>(null)
  const { pushDialog, consumeDialog } = useNavigation()
  const onCloseRef = useRef(onClose)
  onCloseRef.current = onClose

  const availableBuildFields = useMemo(() => {
    const existingSet = new Set(existingBuildKeys)
    const editingBuildKey = editing?.type === 'BUILD' ? editing.key : null
    const list: string[] = BUILD_FIELDS.filter(
      (f) => f === editingBuildKey || !existingSet.has(f),
    )
    if (editingBuildKey && !list.includes(editingBuildKey)) {
      list.unshift(editingBuildKey)
    }
    return list
  }, [existingBuildKeys, editing])

  const existingPropKeySet = useMemo(() => new Set(existingPropKeys), [existingPropKeys])

  const availableTypes = useMemo<GlobalConfigType[]>(
    () => GLOBAL_CONFIG_TYPES.filter((type) => type === 'PROP' || availableBuildFields.length > 0),
    [availableBuildFields.length],
  )

  const [selectedType, setSelectedType] = useState<GlobalConfigType>('BUILD')
  const [key, setKey] = useState('')
  const [value, setValue] = useState('')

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
      const initType: GlobalConfigType = editing?.type ?? availableTypes[0] ?? 'PROP'
      setSelectedType(initType)
      setKey(
        editing
          ? editing.key
          : initType === 'BUILD'
            ? (availableBuildFields[0] ?? '')
            : '',
      )
      setValue(editing ? initialValue : '')
      el.show()
      pushDialog(DIALOG_KEY, () => el.close())
    } else if (!open && el.open) {
      el.close()
    }
  }, [open, editing, initialValue, availableTypes, availableBuildFields, pushDialog])

  const handleTypeChange = (nextVal: string) => {
    const nextType = nextVal as GlobalConfigType
    if (nextType === selectedType) return
    setSelectedType(nextType)
    if (nextType === 'BUILD') {
      setKey(
        editing?.type === 'BUILD'
          ? editing.key
          : (availableBuildFields[0] ?? ''),
      )
    } else {
      setKey(editing?.type === 'PROP' ? editing.key : '')
    }
  }

  const trimmedKey = key.trim()
  const trimmedValue = value.trim()

  const isPropDuplicate =
    selectedType === 'PROP' &&
    trimmedKey.length > 0 &&
    !(editing?.type === 'PROP' && editing.key === trimmedKey) &&
    existingPropKeySet.has(trimmedKey)

  const isPropBadChars =
    selectedType === 'PROP' &&
    trimmedKey.length > 0 &&
    (trimmedKey.includes('=') || trimmedKey.includes('#') || /\s/.test(trimmedKey))

  const isPropKeyInvalid = isPropDuplicate || isPropBadChars

  const canConfirm = Boolean(selectedType && trimmedKey && trimmedValue && !isPropKeyInvalid)

  const handleConfirm = async () => {
    if (!canConfirm) return
    dialogRef.current?.close()
    await onSave(selectedType, trimmedKey, trimmedValue, editing)
  }

  const handleRemove = async () => {
    if (!editing || !onRemove) return
    dialogRef.current?.close()
    await onRemove(editing)
  }

  const handleKeyInput = (e: InputEvent<MdOutlinedTextField>) => {
    setKey(e.currentTarget.value)
  }

  const handleValueInput = (e: InputEvent<MdOutlinedTextField>) => {
    setValue(e.currentTarget.value)
  }

  const handleKeyDown = (e: KeyboardEvent<MdOutlinedTextField>) => {
    if (e.key === 'Enter' && canConfirm) {
      e.preventDefault()
      handleConfirm()
    }
  }

  const { t } = useI18n()

  return (
    <md-dialog
      ref={dialogRef}
      className="w-[calc(100%-32px)] max-w-140"
    >
      <div slot="headline">{t('dialog_global_override_title', 'Global')}</div>
      <div slot="content" className="flex flex-col gap-4 pt-1">
        <SelectField
          label={t('dialog_type', 'Type')}
          value={selectedType}
          options={availableTypes.map((type) => ({
            value: type,
            label: getMasterLabel(type, t),
          }))}
          disabled={availableTypes.length <= 1}
          onChange={handleTypeChange}
        />
        {selectedType === 'BUILD' ? (
          <SelectField
            label={t('dialog_key', 'Key')}
            value={key}
            options={availableBuildFields.map((f) => ({ value: f, label: f }))}
            disabled={availableBuildFields.length === 0}
            onChange={setKey}
          />
        ) : (
          <md-outlined-text-field
            label={t('dialog_key', 'Key')}
            placeholder="ro.product.model"
            value={key}
            error={isPropKeyInvalid}
            onInput={handleKeyInput}
            onKeyDown={handleKeyDown}
            className="w-full"
          />
        )}
        <md-outlined-text-field
          label={t('dialog_value', 'Value')}
          value={value}
          onInput={handleValueInput}
          onKeyDown={handleKeyDown}
          className="w-full"
        />
      </div>
      <div slot="actions" className="flex flex-row items-center gap-2">
        <md-text-button
          type="button"
          className="me-auto!"
          onClick={() => dialogRef.current?.close()}
        >
          {t('dialog_cancel', 'Cancel')}
        </md-text-button>
        {editing && onRemove && (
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
          disabled={!canConfirm}
          onClick={handleConfirm}
        >
          {t('dialog_confirm', 'Confirm')}
        </md-filled-button>
      </div>
    </md-dialog>
  )
}
