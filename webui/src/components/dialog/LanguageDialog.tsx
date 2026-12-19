import { useEffect, useRef, useState } from 'react'
import type { MdDialog } from '@material/web/all'
import { setupDialogAnimation } from '../../hooks/useDialogAnimation'
import { useI18n } from '../../hooks/useI18n'
import { useNavigation } from '../../hooks/useNavigation'
import { i18n } from '../../lib/I18n'
import RadioItem from '../RadioItem'

interface LanguageDialogProps {
  open: boolean
  onClose: () => void
}

const DIALOG_KEY = 'dialog-language'

export default function LanguageDialog({ open, onClose }: LanguageDialogProps) {
  const dialogRef = useRef<MdDialog | null>(null)
  const { pushDialog, consumeDialog } = useNavigation()
  const onCloseRef = useRef(onClose)
  onCloseRef.current = onClose

  const { t, savedLang, availableLangs } = useI18n()
  const [selected, setSelected] = useState<string>(savedLang)
  const langEntries = Object.entries(availableLangs)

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
      setSelected(i18n.getSavedLanguage())
      el.show()
      pushDialog(DIALOG_KEY, () => el.close())
    } else if (!open && el.open) {
      el.close()
    }
  }, [open, pushDialog])

  const handleSelect = async (value: string) => {
    setSelected(value)
    await i18n.setLanguage(value)
    dialogRef.current?.close()
  }

  return (
    <md-dialog
      ref={dialogRef}
      className="w-[calc(100%-32px)] max-w-120"
    >
      <div slot="headline">{t('language_title', 'Language')}</div>
      <form slot="content" method="dialog" className="flex flex-col gap-2">
        <RadioItem
          className="bg-surface-container-low!"
          name="language"
          value="system"
          checked={selected === 'system'}
          label={t('language_system', 'Follow system')}
          onChange={handleSelect}
        />
        <div className="segmented-list-item-group">
          {langEntries.map(([code, label]) => (
            <RadioItem
              key={code}
              className="bg-surface-container-low!"
              name="language"
              value={code}
              checked={selected === code}
              label={label}
              onChange={handleSelect}
            />
          ))}
        </div>
      </form>
      <div slot="actions">
        <md-text-button type="button" onClick={() => dialogRef.current?.close()}>
          {t('help_close', 'Close')}
        </md-text-button>
      </div>
    </md-dialog>
  )
}
