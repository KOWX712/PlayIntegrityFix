import type { ReactNode } from 'react'
import SegmentedListItem from './SegmentedListItem'

interface RadioItemProps {
  name: string
  value: string
  checked?: boolean
  disabled?: boolean
  label: string
  supportingText?: ReactNode
  onChange?: (value: string) => void
  leading?: ReactNode
  className?: string
}

export default function RadioItem({
  name,
  value,
  checked,
  disabled,
  label,
  supportingText,
  onChange,
  leading,
  className = '',
}: RadioItemProps) {
  return (
    <SegmentedListItem
      leading={leading}
      supportingText={supportingText}
      trailing={
        <md-radio
          name={name}
          value={value}
          checked={checked}
          disabled={disabled}
          style={{ pointerEvents: 'none' }}
        />
      }
      onClick={() => onChange?.(value)}
      disabled={disabled}
      className={`${className}`}
    >
      <span className="truncate">{label}</span>
    </SegmentedListItem>
  )
}
