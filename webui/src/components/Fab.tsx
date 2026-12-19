import { useEffect, useRef, type ReactNode } from 'react'
import type { MdFab } from '@material/web/all'

interface FabProps {
  label?: string
  variant?: 'surface' | 'primary' | 'secondary' | 'tertiary'
  size?: 'medium' | 'small' | 'large'
  icon: ReactNode
  onClick?: () => void
  className?: string
}

const FAB_GAP_PX = 16
const activeFabHeights = new Map<symbol, number>()

function syncFabHeightVar(): void {
  let maxHeight = 0
  for (const h of activeFabHeights.values()) {
    if (h > maxHeight) maxHeight = h
  }
  document.documentElement.style.setProperty(
    '--fab-height',
    maxHeight > 0 ? `${Math.ceil(maxHeight) + FAB_GAP_PX}px` : '0px',
  )
}

/**
 * Floating Action Button that publishes its occupied height (+ spacing) to `--fab-height`
 * on `:root`, so `Snackbar` and scrollable `Layout` content automatically clear it.
 */
export default function Fab({
  label,
  variant = 'primary',
  size,
  icon,
  onClick,
  className = '',
}: FabProps) {
  const fabRef = useRef<MdFab | null>(null)

  useEffect(() => {
    const el = fabRef.current
    if (!el) return
    const id = Symbol('fab')

    const measure = () => {
      const h = el.getBoundingClientRect().height || el.offsetHeight
      if (h > 0) {
        activeFabHeights.set(id, h)
        syncFabHeightVar()
      }
    }

    measure()
    const observer = new ResizeObserver(measure)
    observer.observe(el)

    return () => {
      observer.disconnect()
      activeFabHeights.delete(id)
      syncFabHeightVar()
    }
  }, [label, size])

  return (
    <md-fab
      ref={fabRef}
      variant={variant}
      size={size}
      label={label}
      className={`fixed inset-e-4 z-20 ${className}`}
      style={{ bottom: 'calc(16px + var(--bottom-inset, 0px))' }}
      onClick={onClick}
    >
      <md-icon slot="icon">{icon}</md-icon>
    </md-fab>
  )
}
