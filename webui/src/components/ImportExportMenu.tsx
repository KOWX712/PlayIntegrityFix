import { useId, useRef, type ChangeEvent } from 'react'
import type { MdMenu } from '@material/web/all'
import { useI18n } from '../hooks/useI18n'
import { Download, MoreVert, Upload } from './Icon'

interface ImportExportMenuProps {
  onImport: (content: string) => void | Promise<void>
  onExport: () => void | Promise<void>
  disabled?: boolean
  exportDisabled?: boolean
}

export default function ImportExportMenu({
  onImport,
  onExport,
  disabled = false,
  exportDisabled = false,
}: ImportExportMenuProps) {
  const { t } = useI18n()
  const anchorId = useId()
  const menuRef = useRef<MdMenu | null>(null)
  const fileInputRef = useRef<HTMLInputElement | null>(null)

  const toggleMenu = () => {
    const menu = menuRef.current
    if (!menu || disabled) return
    menu.open = !menu.open
  }

  const handleImportClick = () => {
    if (menuRef.current) menuRef.current.open = false
    if (fileInputRef.current) {
      fileInputRef.current.value = ''
      fileInputRef.current.click()
    }
  }

  const handleFileSelected = async (e: ChangeEvent<HTMLInputElement>) => {
    const picked = e.target.files?.[0]
    if (!picked) return
    const text = await picked.text()
    await onImport(text)
  }

  const handleExportClick = async () => {
    if (menuRef.current) menuRef.current.open = false
    await onExport()
  }

  return (
    <div className="relative">
      <md-icon-button id={anchorId} disabled={disabled} onClick={toggleMenu}>
        <md-icon>
          <MoreVert />
        </md-icon>
      </md-icon-button>
      <md-menu
        ref={menuRef}
        anchor={anchorId}
        anchor-corner="end-end"
        menu-corner="start-end"
        className="expressive-menu"
      >
        <md-menu-item className="expressive-menu-item" onClick={handleImportClick}>
          <md-icon slot="start">
            <Download />
          </md-icon>
          <div slot="headline">{t('menu_import', 'Import')}</div>
        </md-menu-item>
        <md-menu-item className="expressive-menu-item" disabled={exportDisabled} onClick={() => !exportDisabled && handleExportClick()}>
          <md-icon slot="start">
            <Upload />
          </md-icon>
          <div slot="headline">{t('menu_export', 'Export')}</div>
        </md-menu-item>
      </md-menu>
      <input
        ref={fileInputRef}
        type="file"
        accept="*/*"
        className="hidden"
        onChange={handleFileSelected}
      />
    </div>
  )
}
