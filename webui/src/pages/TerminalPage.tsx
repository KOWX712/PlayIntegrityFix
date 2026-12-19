import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { ArrowDownward, ClearAll } from '../components/Icon'
import Layout from '../components/Layout'
import TopAppBar from '../components/TopAppBar'
import { useI18n } from '../hooks/useI18n'
import { useNavigation, type TerminalTask } from '../hooks/useNavigation'
import { Cli, type SpawnHandle } from '../lib/Cli'
import { UpdateService } from '../lib/Update'
import type { OutputLine } from '../types'

export interface TerminalAction {
  label: string
  icon?: ReactNode
  disabled?: boolean
  onClick: (lines: OutputLine[]) => void | Promise<void>
}

interface TerminalPageProps {
  title: string
  task: TerminalTask
  action?: TerminalAction
  onTaskComplete?: (task: TerminalTask) => void | Promise<void>
}

const LOGCAT_LEVEL_RE = /^(?:\d{2}-\d{2}\s+\d{2}:\d{2}:\d{2}\.\d+\s+)?([VDIWEFA])\//

function getLineColorClass(line: OutputLine, colorizeLogcat: boolean): string {
  if (line.error) return 'text-error'
  if (colorizeLogcat) {
    const match = LOGCAT_LEVEL_RE.exec(line.content)
    switch (match?.[1]) {
      case 'V':
        return 'text-on-surface-variant'
      case 'D':
        return 'text-blue-600 dark:text-blue-400'
      case 'I':
        return 'text-emerald-600 dark:text-emerald-400'
      case 'W':
        return 'text-amber-600 dark:text-amber-400'
      case 'E':
      case 'F':
      case 'A':
        return 'text-error'
    }
  }
  return 'text-on-surface'
}

const MIN_FONT_SIZE = 9
const MAX_FONT_SIZE = 24
const DEFAULT_FONT_SIZE = 13

export default function TerminalPage({ title, task, action, onTaskComplete }: TerminalPageProps) {
  const { goBack, setBackLocked } = useNavigation()
  const [lines, setLines] = useState<OutputLine[]>([])
  const [running, setRunning] = useState(true)
  const [fontSize, setFontSize] = useState(DEFAULT_FONT_SIZE)
  const [showScrollBtn, setShowScrollBtn] = useState(false)

  const outputRef = useRef<HTMLDivElement | null>(null)
  const stickToBottomRef = useRef(true)
  const isAutoScrollingRef = useRef(false)
  const lastScrollTopRef = useRef(0)
  const autoScrollRafRef = useRef<number | null>(null)
  const logcatHandleRef = useRef<SpawnHandle | null>(null)
  const mountedRef = useRef(true)
  const oneShotStartedRef = useRef(false)
  const onTaskCompleteRef = useRef(onTaskComplete)
  onTaskCompleteRef.current = onTaskComplete

  // Pinch-to-zoom tracking
  const pinchStartDistRef = useRef<number | null>(null)
  const pinchStartFontRef = useRef(DEFAULT_FONT_SIZE)

  const appendLine = useCallback((content: string, error = false) => {
    if (!mountedRef.current) return
    setLines((prev) => {
      // Cap logcat buffer to avoid unbounded DOM growth during long sessions
      const next = prev.length >= 2000 ? prev.slice(prev.length - 1500) : prev
      return [...next, { content, error }]
    })
  }, [])

  const scrollToBottom = useCallback((smooth = false) => {
    const el = outputRef.current
    if (!el) return
    stickToBottomRef.current = true
    setShowScrollBtn(false)
    isAutoScrollingRef.current = true
    if (smooth) {
      el.scrollTo({ top: el.scrollHeight, behavior: 'smooth' })
    } else {
      el.scrollTop = el.scrollHeight
    }
    lastScrollTopRef.current = el.scrollTop
    if (autoScrollRafRef.current !== null) {
      cancelAnimationFrame(autoScrollRafRef.current)
    }
    autoScrollRafRef.current = requestAnimationFrame(() => {
      autoScrollRafRef.current = null
      isAutoScrollingRef.current = false
      if (outputRef.current) {
        lastScrollTopRef.current = outputRef.current.scrollTop
      }
    })
  }, [])

  // Keep pinned to bottom synchronously on new output when auto-scroll is active
  useLayoutEffect(() => {
    if (!stickToBottomRef.current) return
    scrollToBottom(false)
  }, [lines, running, fontSize, scrollToBottom])

  useEffect(() => {
    return () => {
      if (autoScrollRafRef.current !== null) {
        cancelAnimationFrame(autoScrollRafRef.current)
      }
    }
  }, [])

  const handleScroll = useCallback(() => {
    const el = outputRef.current
    if (!el) return
    if (isAutoScrollingRef.current) {
      lastScrollTopRef.current = el.scrollTop
      return
    }
    const distanceFromBottom = el.scrollHeight - el.scrollTop - el.clientHeight
    if (distanceFromBottom <= 48) {
      stickToBottomRef.current = true
      setShowScrollBtn(false)
    } else if (el.scrollTop < lastScrollTopRef.current - 2) {
      stickToBottomRef.current = false
      setShowScrollBtn(true)
    }
    lastScrollTopRef.current = el.scrollTop
  }, [])

  // Execute task on mount; cleanup kills logcat and unlocks navigation
  useEffect(() => {
    mountedRef.current = true

    if (task.kind === 'logs') {
      setLines([])
      setRunning(true)
      setBackLocked(false)
      let active = true
      const handle = Cli.spawnPifLogcat(
        (line, isError) => {
          if (!active) return
          appendLine(line, isError)
        },
        () => {
          if (!active || !mountedRef.current) return
          setRunning(false)
        },
      )
      logcatHandleRef.current = handle

      return () => {
        active = false
        mountedRef.current = false
        logcatHandleRef.current = null
        handle.kill().catch(() => {})
      }
    }

    // One-shot blocking tasks (fetch-github, fetch-autopif)
    if (oneShotStartedRef.current) {
      return () => {
        mountedRef.current = false
      }
    }
    oneShotStartedRef.current = true
    setRunning(true)
    setBackLocked(true)

    const runOneShot = async () => {
      try {
        if (task.kind === 'fetch-github') {
          await UpdateService.fetchFromGithub(task.product, appendLine)
        } else if (task.kind === 'fetch-autopif') {
          await UpdateService.runAutopifOta(appendLine)
          await UpdateService.runAutopif(task.model, task.product, appendLine)
        }
      } catch (err: unknown) {
        const msg = err instanceof Error ? err.message : String(err)
        appendLine(`[!] ${msg}`, true)
      } finally {
        setBackLocked(false)
        if (mountedRef.current) {
          setRunning(false)
        }
        await onTaskCompleteRef.current?.(task)
      }
    }

    runOneShot()

    return () => {
      mountedRef.current = false
      setBackLocked(false)
    }
  }, [task, appendLine, setBackLocked])

  const isBlockingTask = task.kind !== 'logs'
  const backDisabled = isBlockingTask && running

  const handleBack = useCallback(async () => {
    if (backDisabled) return
    if (logcatHandleRef.current) {
      const handle = logcatHandleRef.current
      logcatHandleRef.current = null
      await handle.kill().catch(() => {})
    }
    goBack()
  }, [backDisabled, goBack])

  // Pinch zoom & Ctrl+wheel zoom
  useEffect(() => {
    const el = outputRef.current
    if (!el) return

    const getTouchDist = (t1: Touch, t2: Touch) =>
      Math.hypot(t2.clientX - t1.clientX, t2.clientY - t1.clientY)

    const onTouchStart = (e: TouchEvent) => {
      if (e.touches.length === 2) {
        pinchStartDistRef.current = getTouchDist(e.touches[0], e.touches[1])
        pinchStartFontRef.current = fontSize
      }
    }

    const onTouchMove = (e: TouchEvent) => {
      if (e.touches.length === 2 && pinchStartDistRef.current !== null) {
        e.preventDefault()
        const scale = getTouchDist(e.touches[0], e.touches[1]) / pinchStartDistRef.current
        const next = Math.min(MAX_FONT_SIZE, Math.max(MIN_FONT_SIZE, pinchStartFontRef.current * scale))
        setFontSize(next)
      }
    }

    const onTouchEnd = () => {
      pinchStartDistRef.current = null
    }

    const onWheel = (e: WheelEvent) => {
      if (!e.ctrlKey) return
      e.preventDefault()
      setFontSize((prev) =>
        Math.min(MAX_FONT_SIZE, Math.max(MIN_FONT_SIZE, prev + (e.deltaY < 0 ? 1 : -1))),
      )
    }

    el.addEventListener('touchstart', onTouchStart, { passive: true })
    el.addEventListener('touchmove', onTouchMove, { passive: false })
    el.addEventListener('touchend', onTouchEnd)
    el.addEventListener('wheel', onWheel, { passive: false })
    return () => {
      el.removeEventListener('touchstart', onTouchStart)
      el.removeEventListener('touchmove', onTouchMove)
      el.removeEventListener('touchend', onTouchEnd)
      el.removeEventListener('wheel', onWheel)
    }
  }, [fontSize])

  const { t } = useI18n()

  return (
    <Layout
      noScroll
      header={
        <TopAppBar
          title={title}
          showBack
          backDisabled={backDisabled}
          onBack={handleBack}
          trailing={
            <md-icon-button
              title={t('terminal_clear', 'Clear')}
              aria-label={t('terminal_clear', 'Clear')}
              onClick={() => {
                setLines([])
                stickToBottomRef.current = true
                setShowScrollBtn(false)
              }}
            >
              <md-icon>
                <ClearAll />
              </md-icon>
            </md-icon-button>
          }
        />
      }
    >
      <div className="relative flex-1 min-h-0 flex flex-col">
        <div
          ref={outputRef}
          dir="ltr"
          onScroll={handleScroll}
          className="flex-1 min-h-0 overflow-y-auto rounded-2xl bg-surface p-4 font-mono text-left whitespace-pre-wrap break-all select-text"
          style={{ fontSize: `${fontSize}px`, lineHeight: 1.45 }}
        >
          {lines.map((line, i) => (
            <div key={i} className={getLineColorClass(line, task.kind === 'logs')}>
              {line.content || '\u00A0'}
            </div>
          ))}
          {running && (
            <div className="mt-2 flex items-center gap-2 text-on-surface-variant text-xs select-none">
              <md-circular-progress indeterminate style={{ '--md-circular-progress-size': '18px' } as React.CSSProperties} />
            </div>
          )}
        </div>
        {showScrollBtn && (
          <md-fab
            size="small"
            variant="secondary"
            className="absolute bottom-3 inset-e-3"
            onClick={() => scrollToBottom(true)}
          >
            <md-icon slot="icon">
              <ArrowDownward />
            </md-icon>
          </md-fab>
        )}
      </div>

      {action && (
        <md-filled-button
          type="button"
          className="w-full shrink-0"
          disabled={action.disabled || lines.length === 0}
          onClick={() => action.onClick(lines)}
        >
          {action.icon}
          {action.label}
        </md-filled-button>
      )}
    </Layout>
  )
}
