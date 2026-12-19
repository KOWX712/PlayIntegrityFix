import type { MouseEvent, ReactNode } from 'react'

export interface SegmentedListItemProps {
  leading?: ReactNode
  children: ReactNode
  supportingText?: ReactNode
  trailing?: ReactNode
  className?: string
  onClick?: () => void
  onContextMenu?: (e: MouseEvent<HTMLDivElement>) => void
  disabled?: boolean
}

export default function SegmentedListItem({
  leading,
  children,
  supportingText,
  trailing,
  className = '',
  onClick,
  onContextMenu,
  disabled = false,
}: SegmentedListItemProps) {
  const interactive = !disabled && (!!onClick || !!onContextMenu)

  const handleClick = () => {
    if (disabled) return
    onClick?.()
  }

  const handleContextMenu = (e: MouseEvent<HTMLDivElement>) => {
    if (disabled || !onContextMenu) return
    e.preventDefault()
    onContextMenu(e)
  }

  return (
    <div
      data-disabled={disabled ? 'true' : undefined}
      className={`segmented-list-item relative overflow-hidden flex items-center gap-4 px-4 py-2 min-h-8 select-none bg-surface-bright ${
        disabled ? 'opacity-50' : ''
      } ${className}`}
      onClick={handleClick}
      onContextMenu={handleContextMenu}
    >
      {leading && <span className="flex items-center shrink-0">{leading}</span>}
      <div className="flex-1 flex flex-col justify-center min-w-0">
        <div className="flex items-center gap-2 min-w-0 text-base leading-snug text-on-surface">
          {children}
        </div>
        {supportingText && (
          <div className="text-xs leading-normal text-on-surface-variant mt-0.5 break-all">
            {supportingText}
          </div>
        )}
      </div>
      {trailing && <span className="flex items-center shrink-0">{trailing}</span>}
      <md-ripple disabled={disabled || !interactive} />
    </div>
  )
}
