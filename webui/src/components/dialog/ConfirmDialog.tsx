import { useEffect, useRef } from 'react'
import type { MdDialog } from '@material/web/all'
import { setupDialogAnimation } from '../../hooks/useDialogAnimation'
import { useI18n } from '../../hooks/useI18n'
import { useNavigation } from '../../hooks/useNavigation'

interface ConfirmDialogProps {
  open: boolean
  dialogKey: string
  title: string
  body: string
  confirmLabel?: string
  cancelLabel?: string
  onConfirm: () => void | Promise<void>
  onClose: () => void
}

export default function ConfirmDialog({
  open,
  dialogKey,
  title,
  body,
  confirmLabel,
  cancelLabel,
  onConfirm,
  onClose,
}: ConfirmDialogProps) {
  const dialogRef = useRef<MdDialog | null>(null)
  const confirmedRef = useRef(false)
  const { t } = useI18n()
  const { pushDialog, consumeDialog } = useNavigation()
  const onCloseRef = useRef(onClose)
  onCloseRef.current = onClose

  useEffect(() => {
    const el = dialogRef.current
    if (!el) return
    setupDialogAnimation(el)
    const handleClose = () => {
      consumeDialog(dialogKey)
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
  }, [dialogKey, consumeDialog])

  useEffect(() => {
    const el = dialogRef.current
    if (!el) return
    if (open && !el.open) {
      confirmedRef.current = false
      el.show()
      pushDialog(dialogKey, () => el.close())
    } else if (!open && el.open) {
      el.close()
    }
  }, [open, dialogKey, pushDialog])

  const handleConfirm = async () => {
    if (confirmedRef.current) return
    confirmedRef.current = true
    dialogRef.current?.close()
    await onConfirm()
  }

  return (
    <md-dialog
      ref={dialogRef}
      className="w-[calc(100%-32px)] max-w-120"
    >
      <div slot="headline">{title}</div>
      <div slot="content" className="text-sm text-on-surface-variant leading-relaxed">
        {body}
      </div>
      <div slot="actions" className="flex flex-row gap-2">
        <md-outlined-button type="button" onClick={() => dialogRef.current?.close()}>
          {cancelLabel ?? t('dialog_cancel', 'Cancel')}
        </md-outlined-button>
        <md-filled-button type="button" onClick={handleConfirm}>
          {confirmLabel ?? t('dialog_confirm', 'Confirm')}
        </md-filled-button>
      </div>
    </md-dialog>
  )
}
