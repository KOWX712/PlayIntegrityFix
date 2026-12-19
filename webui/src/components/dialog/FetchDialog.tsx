import { useCallback, useEffect, useRef } from 'react'
import type { MdDialog, MdRadio } from '@material/web/all'
import { setupDialogAnimation } from '../../hooks/useDialogAnimation'
import { useI18n } from '../../hooks/useI18n'
import { useNavigation } from '../../hooks/useNavigation'
import type { DeviceInfo } from '../../types'
import RadioItem from '../RadioItem'

interface FetchDialogProps {
  open: boolean
  devices: DeviceInfo[]
  selectedDevice: DeviceInfo | null
  error: boolean
  onDeviceSelect: (device: DeviceInfo | null) => void
  onSelectGithub: (product: string) => void
  onSelectAutopif: (model?: string | null, product?: string | null) => void
  onClose: () => void
}

const DIALOG_KEY = 'dialog-fetch'

export default function FetchDialog({
  open,
  devices,
  selectedDevice,
  error,
  onDeviceSelect,
  onSelectGithub,
  onSelectAutopif,
  onClose,
}: FetchDialogProps) {
  const dialogRef = useRef<MdDialog | null>(null)
  const { pushDialog, consumeDialog } = useNavigation()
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

  const scrollSelectedIntoView = useCallback(() => {
    const dialog = dialogRef.current
    if (!dialog?.shadowRoot || !selectedDevice) return
    try {
      const scroller = dialog.shadowRoot.querySelector<HTMLElement>('.scroller')
      if (!scroller) return
      const radios = Array.from(dialog.querySelectorAll<MdRadio>('md-radio'))
      const radio = radios.find((r) => r.value === selectedDevice.product)
      if (!radio) return
      const radioRect = radio.getBoundingClientRect()
      const scrollerRect = scroller.getBoundingClientRect()
      const visibleOffset = radioRect.top - scrollerRect.top
      scroller.scrollTo({ top: scroller.scrollTop + visibleOffset - 16, behavior: 'smooth' })
    } catch { /* ignore */ }
  }, [selectedDevice])

  useEffect(() => {
    if (open) scrollSelectedIntoView()
  }, [open, scrollSelectedIntoView])

  useEffect(() => {
    const el = dialogRef.current
    if (!el) return
    el.addEventListener('opened', scrollSelectedIntoView)
    return () => el.removeEventListener('opened', scrollSelectedIntoView)
  }, [scrollSelectedIntoView])

  const handleConfirmGithub = () => {
    if (!selectedDevice) return
    onSelectGithub(selectedDevice.product)
  }

  const handleConfirmAutopif = () => {
    onSelectAutopif(selectedDevice?.model, selectedDevice?.product)
  }

  const { t } = useI18n()

  return (
    <md-dialog
      id="select-device-dialog"
      ref={dialogRef}
      className="w-[calc(100%-32px)] max-w-200"
    >
      <div slot="headline">{t('device_list_title', 'Select Device')}</div>
      <form slot="content" method="dialog" id="device-list" className="flex flex-col gap-2">
        <RadioItem
          className="bg-surface-container-low!"
          name="device"
          value="random"
          label={t('device_list_random', 'Random')}
          onChange={() => {
            if (devices.length > 0) {
              let ri: number
              do {
                ri = Math.floor(Math.random() * devices.length)
              } while (devices[ri].product === selectedDevice?.product && devices.length > 1)
              onDeviceSelect(devices[ri])
            } else {
              onDeviceSelect(null)
            }
          }}
        />

        {devices.length > 0 ? (
          <div className="segmented-list-item-group">
            {devices.map((device) => (
              <RadioItem
                className="bg-surface-container-low!"
                key={device.product}
                name="device"
                value={device.product}
                checked={selectedDevice?.product === device.product}
                label={device.model}
                onChange={() => onDeviceSelect(device)}
              />
            ))}
          </div>
        ) : (
          <div id="device-list-status" className={error ? 'text-error font-medium py-2' : 'py-2 text-on-surface-variant'}>
            {error ? t('device_list_load_failed', 'Failed to load device list') : t('device_list_loading', 'Loading...')}
          </div>
        )}
      </form>
      <form slot="actions" method="dialog" className="flex flex-row gap-2">
        <md-text-button
          id="cancel-fetch"
          type="button"
          className="me-auto!"
          onClick={() => dialogRef.current?.close()}
        >
          {t('device_list_button_cancel', 'Cancel')}
        </md-text-button>
        <md-outlined-button
          id="autopif"
          type="button"
          onClick={handleConfirmAutopif}
        >
          {t('device_list_button_autopif', 'Autopif')}
        </md-outlined-button>
        <md-filled-button
          id="confirm-fetch"
          type="button"
          disabled={!selectedDevice}
          onClick={handleConfirmGithub}
        >
          {t('device_list_button_github', 'GitHub')}
        </md-filled-button>
      </form>
    </md-dialog>
  )
}
