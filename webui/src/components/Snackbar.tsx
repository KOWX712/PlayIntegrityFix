import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
} from 'react'

interface SnackbarContextValue {
  show: (msg: string, success?: boolean, duration?: number) => void
}

const SnackbarContext = createContext<SnackbarContextValue | null>(null)

export function SnackbarProvider({ children }: { children: ReactNode }) {
  const [message, setMessage] = useState('')
  const [visible, setVisible] = useState(false)
  const [isError, setIsError] = useState(false)

  const elementRef = useRef<HTMLDivElement | null>(null)
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null)
  const dismissTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null)

  const swipeStartXRef = useRef(0)
  const swipeStartYRef = useRef(0)
  const swipingRef = useRef(false)
  const currentXRef = useRef(0)

  const resetInlineStyles = useCallback(() => {
    const el = elementRef.current
    if (!el) return
    el.style.transition = ''
    el.style.transform = ''
    el.style.opacity = ''
    swipingRef.current = false
    currentXRef.current = 0
  }, [])

  const show = useCallback(
    (msg: string, success = true, duration = 3000) => {
      if (timerRef.current) clearTimeout(timerRef.current)
      if (dismissTimerRef.current) clearTimeout(dismissTimerRef.current)

      resetInlineStyles()
      setMessage(msg)
      setIsError(!success)
      setVisible(true)

      timerRef.current = setTimeout(() => {
        setVisible(false)
      }, duration)
    },
    [resetInlineStyles],
  )

  useEffect(() => {
    return () => {
      if (timerRef.current) clearTimeout(timerRef.current)
      if (dismissTimerRef.current) clearTimeout(dismissTimerRef.current)
    }
  }, [])

  const handlePointerDown = useCallback(
    (e: ReactPointerEvent<HTMLDivElement>) => {
      const el = elementRef.current
      if (!el || !visible || swipingRef.current) return

      if (timerRef.current) {
        clearTimeout(timerRef.current)
        timerRef.current = null
      }

      swipeStartXRef.current = e.clientX
      swipeStartYRef.current = e.clientY
      currentXRef.current = 0

      const onPointerMove = (moveEvent: PointerEvent) => {
        const deltaX = moveEvent.clientX - swipeStartXRef.current
        const deltaY = moveEvent.clientY - swipeStartYRef.current

        if (!swipingRef.current && Math.abs(deltaY) > Math.abs(deltaX) && Math.abs(deltaY) > 5) {
          cleanup()
          return
        }
        if (!swipingRef.current && Math.abs(deltaX) > 5) {
          swipingRef.current = true
        }
        if (!swipingRef.current) return

        currentXRef.current = deltaX
        el.style.transition = 'none'
        el.style.transform = `translateX(${deltaX}px)`
        const maxDistance = Math.max(el.offsetWidth * 0.5, 1)
        el.style.opacity = String(Math.max(0, 1 - Math.abs(deltaX) / maxDistance))
      }

      const onPointerUp = () => {
        cleanup()
        if (!swipingRef.current) {
          timerRef.current = setTimeout(() => setVisible(false), 2000)
          return
        }

        const threshold = el.offsetWidth * 0.3
        if (Math.abs(currentXRef.current) > threshold) {
          const sign = Math.sign(currentXRef.current)
          el.style.transition = 'transform 0.3s ease, opacity 0.3s ease'
          el.style.transform = `translateX(${sign * el.offsetWidth}px)`
          el.style.opacity = '0'

          dismissTimerRef.current = setTimeout(() => {
            setVisible(false)
            resetInlineStyles()
          }, 300)
        } else {
          el.style.transition = 'transform 0.3s ease, opacity 0.2s ease'
          el.style.transform = ''
          el.style.opacity = ''
          swipingRef.current = false
          currentXRef.current = 0
          timerRef.current = setTimeout(() => setVisible(false), 2000)
        }
      }

      const cleanup = () => {
        document.removeEventListener('pointermove', onPointerMove)
        document.removeEventListener('pointerup', onPointerUp)
        document.removeEventListener('pointercancel', onPointerUp)
      }

      document.addEventListener('pointermove', onPointerMove)
      document.addEventListener('pointerup', onPointerUp)
      document.addEventListener('pointercancel', onPointerUp)
    },
    [visible, resetInlineStyles],
  )

  const value = useMemo<SnackbarContextValue>(() => ({ show }), [show])

  return (
    <SnackbarContext.Provider value={value}>
      {children}
      <div className="snackbar-host">
        <div
          ref={elementRef}
          className={`snackbar${visible ? '' : ' hide'}${isError ? ' error' : ''}`}
          onPointerDown={handlePointerDown}
          role="status"
          aria-live="polite"
        >
          <div className="snackbar-text">{message}</div>
        </div>
      </div>
    </SnackbarContext.Provider>
  )
}

export function useSnackbar(): SnackbarContextValue {
  const ctx = useContext(SnackbarContext)
  if (!ctx) throw new Error('useSnackbar must be used inside SnackbarProvider')
  return ctx
}
