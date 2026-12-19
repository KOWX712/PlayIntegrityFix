import type { ReactNode } from 'react'
import { ArrowBack } from './Icon'

interface TopAppBarProps {
  title: string
  subtitle?: string
  showBack?: boolean
  backDisabled?: boolean
  onBack?: () => void
  trailing?: ReactNode
}

export default function TopAppBar({
  title,
  subtitle,
  showBack = false,
  backDisabled = false,
  onBack,
  trailing,
}: TopAppBarProps) {
  return (
    <header className="w-full flex items-center justify-between h-16 shrink-0 px-2 box-border select-none">
      <div className="flex items-center gap-1 min-w-0 flex-1">
        {showBack ? (
          <md-filled-tonal-icon-button
            disabled={backDisabled}
            onClick={() => !backDisabled && onBack?.()}
            className='px-2'
            style={
              { '--md-filled-tonal-icon-button-container-color': 'var(--md-sys-color-surface-bright)' } as React.CSSProperties
            }
          >
            <md-icon>
              <ArrowBack className="rtl:rotate-180" />
            </md-icon>
          </md-filled-tonal-icon-button>
        ) : (
          <div className="w-2 shrink-0" />
        )}
        <div className="text-xl flex flex-row items-baseline gap-2 min-w-0 truncate">
          <span className="truncate">{title}</span>
          {subtitle && <span className="text-sm text-outline shrink-0">{subtitle}</span>}
        </div>
      </div>
      {trailing && <div className="flex items-center shrink-0">{trailing}</div>}
    </header>
  )
}
