import type { MouseEvent, ReactNode } from 'react'
import SegmentedListItem from './SegmentedListItem'

interface SwitchItemProps {
  label: string
  supportingText?: ReactNode
  selected?: boolean
  disabled?: boolean
  onChange?: (selected: boolean) => void
  onContextMenu?: (e: MouseEvent<HTMLDivElement>) => void
  leading?: ReactNode
  className?: string
}

export default function SwitchItem({
  label,
  supportingText,
  selected,
  disabled,
  onChange,
  onContextMenu,
  leading,
  className,
}: SwitchItemProps) {
  return (
    <SegmentedListItem
      leading={leading}
      supportingText={supportingText}
      trailing={
        <md-switch
          icons
          selected={selected}
          disabled={disabled}
          style={{ pointerEvents: 'none' }}
        />
      }
      onClick={() => onChange?.(!selected)}
      onContextMenu={onContextMenu}
      disabled={disabled}
      className={className}
    >
      <span className="truncate">{label}</span>
    </SegmentedListItem>
  )
}
