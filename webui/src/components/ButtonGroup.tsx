import type { ReactNode } from 'react'

export interface ButtonGroupItem {
  key: string
  label: string
  icon?: ReactNode
  variant?: 'tonal' | 'danger' | 'filled'
  disabled?: boolean
  onClick: () => void
}

interface ButtonGroupProps {
  items: ButtonGroupItem[]
  className?: string
}

export default function ButtonGroup({ items, className = '' }: ButtonGroupProps) {
  return (
    <div className={`expressive-button-group ${className}`}>
      {items.map((item) => {
        const variantClass =
          item.variant === 'danger'
            ? 'bg-error text-on-error'
            : item.variant === 'filled'
              ? 'bg-primary text-on-primary'
              : 'bg-secondary-container text-on-secondary-container'

        return (
          <button
            key={item.key}
            type="button"
            disabled={item.disabled}
            onClick={item.onClick}
            className={`expressive-button-group-item relative overflow-hidden border-0 flex items-center justify-center gap-2 h-10 px-4 text-sm font-medium select-none disabled:opacity-50 ${variantClass}`}
          >
            {item.icon && <span className="flex items-center shrink-0">{item.icon}</span>}
            <span className="truncate">{item.label}</span>
            <md-ripple disabled={item.disabled} />
          </button>
        )
      })}
    </div>
  )
}
