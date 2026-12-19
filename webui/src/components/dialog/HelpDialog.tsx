import { useCallback, useEffect, useRef } from 'react'
import type { MdDialog } from '@material/web/all'
import { setupDialogAnimation } from '../../hooks/useDialogAnimation'
import { useI18n } from '../../hooks/useI18n'
import { useNavigation } from '../../hooks/useNavigation'
import { Cli } from '../../lib/Cli'
import { PlayArrow } from '../Icon'
import { useSnackbar } from '../Snackbar'

interface HelpDialogProps {
  open: boolean
  onClose: () => void
}

const DIALOG_KEY = 'dialog-help'

export default function HelpDialog({ open, onClose }: HelpDialogProps) {
  const dialogRef = useRef<MdDialog | null>(null)
  const { pushDialog, consumeDialog } = useNavigation()
  const snackbar = useSnackbar()
  const onCloseRef = useRef(onClose)
  onCloseRef.current = onClose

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
      el.show()
      pushDialog(DIALOG_KEY, () => el.close())
    } else if (!open && el.open) {
      el.close()
    }
  }, [open, pushDialog])

  const handleRomSignCheck = useCallback(async () => {
    const sig = await Cli.checkRomSignature()
    if (sig) {
      snackbar.show(`ROM signature: ${sig}`, true, 4000)
    } else {
      snackbar.show('Could not determine ROM signature', false, 4000)
    }
  }, [snackbar])

  const { t } = useI18n()

  return (
    <md-dialog
      id="help-dialog"
      ref={dialogRef}
      className="w-[calc(100%-32px)] max-w-200"
    >
      <div slot="headline">{t('help_title', 'Documentation')}</div>
      <form slot="content" method="dialog" className="text-sm leading-relaxed">
        <div className="mb-6">
          <p className="text-base font-medium my-0">{t('master_build', 'Spoof Build')}</p>
          <ul className="px-4 my-1.5 text-on-surface-variant">
            <li>{t('help_spoof_build')}</li>
          </ul>
        </div>
        <div className="mb-6">
          <p className="text-base font-medium my-0">{t('master_prop', 'Spoof Prop')}</p>
          <ul className="px-4 my-1.5 text-on-surface-variant">
            <li>{t('help_spoof_props')}</li>
          </ul>
        </div>
        <div className="mb-6">
          <p className="text-base font-medium my-0">{t('master_provider', 'Spoof Provider')}</p>
          <ul className="px-4 my-1.5 text-on-surface-variant">
            <li>{t('help_spoof_provider')}</li>
          </ul>
        </div>
        <div className="mb-6">
          <p className="text-base font-medium my-0">{t('master_signature', 'Spoof Signature')}</p>
          <ul className="px-4 my-1.5 text-on-surface-variant">
            <li>{t('help_spoof_signature')}</li>
          </ul>
          <div className="flex items-center gap-2 p-2.5 rounded-xl bg-surface-dim text-on-surface-variant break-all">
            <code dir="ltr" className="text-xs text-left flex-1">
              unzip -l /system/etc/security/otacerts.zip | grep -oE &quot;testkey|releasekey&quot;
            </code>
            <md-outlined-icon-button
              type="button"
              className="shrink-0!"
              style={{ '--md-sys-shape-corner-full': '8px' } as React.CSSProperties}
              onClick={handleRomSignCheck}
            >
              <md-icon>
                <PlayArrow />
              </md-icon>
            </md-outlined-icon-button>
          </div>
        </div>

        <md-divider />

        <div className="mt-6 mb-6">
          <p className="text-base font-medium my-0">{t('action_fetch', 'Fetch')}</p>
          <ul className="px-4 my-1.5 text-on-surface-variant">
            <li>{t('help_fetch_github')}</li>
            <li>{t('help_fetch_autopif')}</li>
          </ul>
        </div>
        <div className="mb-6">
          <p className="text-base font-medium my-0">{t('action_auto_security_patch', 'Sync security patch')}</p>
          <ul className="px-4 my-1.5 text-on-surface-variant">
            <li>{t('help_auto_security_patch')}</li>
            <li>{t('help_auto_security_patch_note')}</li>
          </ul>
        </div>
        <div className="mb-2">
          <p className="text-base font-medium my-0">{t('action_script_only_mode', 'Script only mode')}</p>
          <ul className="px-4 my-1.5 text-on-surface-variant">
            <li>{t('help_script_only_mode')}</li>
          </ul>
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
