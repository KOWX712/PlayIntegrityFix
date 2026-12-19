import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from 'react'

export type TerminalTask =
  | { kind: 'logs' }
  | { kind: 'fetch-github'; product: string }
  | { kind: 'fetch-autopif'; model?: string | null; product?: string | null }

export type Route =
  | { name: 'home' }
  | { name: 'global' }
  | { name: 'custom' }
  | { name: 'terminal'; title: string; task: TerminalTask }

export type NavigationDirection = 'forward' | 'back' | 'none'

interface RouteStackEntry {
  key: string
  route: Route
}

interface HistoryEntry {
  key: string
  kind: 'page' | 'dialog'
  route?: Route
  onDismiss?: () => void
}

interface NavigationContextValue {
  route: Route
  routeKey: string
  direction: NavigationDirection
  canGoBack: boolean
  backLocked: boolean
  navigate: (route: Route) => void
  goBack: () => void
  setBackLocked: (locked: boolean) => void
  pushDialog: (key: string, onDismiss: () => void) => void
  consumeDialog: (key: string) => void
}

const NavigationContext = createContext<NavigationContextValue | null>(null)

let seq = 0
function nextKey(prefix: string): string {
  seq += 1
  return `${prefix}-${seq}`
}

export function NavigationProvider({ children }: { children: ReactNode }) {
  const [routeStack, setRouteStack] = useState<RouteStackEntry[]>([
    { key: 'page-home-0', route: { name: 'home' } },
  ])
  const [direction, setDirection] = useState<NavigationDirection>('none')
  const [backLocked, setBackLockedState] = useState(false)

  const historyStackRef = useRef<HistoryEntry[]>([])
  const backLockedRef = useRef(false)
  const ignorePopCountRef = useRef(0)

  const setBackLocked = useCallback((locked: boolean) => {
    backLockedRef.current = locked
    setBackLockedState(locked)
  }, [])

  const navigate = useCallback((nextRoute: Route) => {
    const key = nextKey(`page-${nextRoute.name}`)
    const stack = historyStackRef.current
    if (stack.length > 0 && stack[stack.length - 1].kind === 'dialog') {
      stack.pop()
      stack.push({ key, kind: 'page', route: nextRoute })
      window.history.replaceState({ key }, '')
    } else {
      stack.push({ key, kind: 'page', route: nextRoute })
      window.history.pushState({ key }, '')
    }
    document.body.style.overflow = ''
    setDirection('forward')
    setRouteStack((prev) => [...prev, { key, route: nextRoute }])
  }, [])

  const pushDialog = useCallback((key: string, onDismiss: () => void) => {
    // Avoid duplicate entry for the same dialog key
    const existingIdx = historyStackRef.current.findIndex((e) => e.kind === 'dialog' && e.key === key)
    if (existingIdx !== -1) {
      historyStackRef.current[existingIdx].onDismiss = onDismiss
      return
    }
    historyStackRef.current.push({ key, kind: 'dialog', onDismiss })
    window.history.pushState({ key }, '')
  }, [])

  const consumeDialog = useCallback((key: string) => {
    const stack = historyStackRef.current
    const idx = stack.findIndex((e) => e.kind === 'dialog' && e.key === key)
    if (idx === -1) return
    const isTop = idx === stack.length - 1
    stack.splice(idx, 1)
    if (isTop) {
      ignorePopCountRef.current += 1
      window.history.back()
    }
  }, [])

  const goBack = useCallback(() => {
    if (backLockedRef.current) return
    if (historyStackRef.current.length === 0) return
    window.history.back()
  }, [])

  useEffect(() => {
    const onPopState = (event: PopStateEvent) => {
      if (ignorePopCountRef.current > 0) {
        ignorePopCountRef.current -= 1
        return
      }

      const stack = historyStackRef.current
      if (stack.length === 0) return

      // Block back navigation while an uninterruptible task (e.g. autopif/fetch) is running
      if (backLockedRef.current) {
        const top = stack[stack.length - 1]
        window.history.pushState({ key: top.key }, '')
        return
      }

      const targetKey = event.state?.key as string | undefined
      let poppedPages = 0

      while (stack.length > 0) {
        const top = stack[stack.length - 1]
        if (top.key === targetKey) break
        stack.pop()
        if (top.kind === 'dialog') {
          top.onDismiss?.()
        } else {
          poppedPages += 1
        }
      }

      if (poppedPages > 0) {
        setDirection('back')
        setRouteStack((prev) => {
          const nextLen = Math.max(1, prev.length - poppedPages)
          return prev.slice(0, nextLen)
        })
      }
    }

    window.addEventListener('popstate', onPopState)
    return () => window.removeEventListener('popstate', onPopState)
  }, [])

  const current = routeStack[routeStack.length - 1]
  const route = current.route
  const routeKey = current.key
  const canGoBack = routeStack.length > 1

  const value = useMemo<NavigationContextValue>(
    () => ({
      route,
      routeKey,
      direction,
      canGoBack,
      backLocked,
      navigate,
      goBack,
      setBackLocked,
      pushDialog,
      consumeDialog,
    }),
    [route, routeKey, direction, canGoBack, backLocked, navigate, goBack, setBackLocked, pushDialog, consumeDialog],
  )

  return <NavigationContext.Provider value={value}>{children}</NavigationContext.Provider>
}

export function useNavigation(): NavigationContextValue {
  const ctx = useContext(NavigationContext)
  if (!ctx) throw new Error('useNavigation must be used inside NavigationProvider')
  return ctx
}
