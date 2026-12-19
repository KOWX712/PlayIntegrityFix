import { useEffect, useRef } from 'react'
import type { MdOutlinedSelect } from '@material/web/all'

export interface SelectOption {
  value: string
  label: string
}

interface SelectFieldProps {
  label: string
  value: string
  options: SelectOption[]
  disabled?: boolean
  onChange: (value: string) => void
  className?: string
}

/**
 * React wrapper around `@material/web`'s `<md-outlined-select>` that reliably
 * bridges native `change`/`input` events and syncs selected value inside dialogs.
 */
export default function SelectField({
  label,
  value,
  options,
  disabled = false,
  onChange,
  className = '',
}: SelectFieldProps) {
  const selectRef = useRef<MdOutlinedSelect | null>(null)
  const onChangeRef = useRef(onChange)
  onChangeRef.current = onChange

  useEffect(() => {
    const el = selectRef.current
    if (!el) return

    const handleChange = () => {
      const next = el.value ?? ''
      if (next !== value) {
        onChangeRef.current(next)
      }
    }

    el.addEventListener('change', handleChange)
    el.addEventListener('input', handleChange)
    return () => {
      el.removeEventListener('change', handleChange)
      el.removeEventListener('input', handleChange)
    }
  }, [value])

  useEffect(() => {
    const el = selectRef.current
    if (!el) return
    if (el.value !== value) {
      el.value = value
    }
  }, [value, options])

  return (
    <md-outlined-select
      ref={selectRef}
      label={label}
      value={value}
      disabled={disabled}
      menu-positioning="popover"
      clamp-menu-width
      className={`w-full ${className}`}
    >
      {options.map((opt) => (
        <md-select-option
          key={opt.value}
          value={opt.value}
          selected={opt.value === value}
        >
          <div slot="headline">{opt.label}</div>
        </md-select-option>
      ))}
    </md-outlined-select>
  )
}
