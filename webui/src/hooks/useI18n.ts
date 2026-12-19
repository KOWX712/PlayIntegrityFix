import { useSyncExternalStore } from 'react'
import { i18n } from '../lib/I18n'

export type TranslateFn = (key: string, fallback?: string, ...args: (string | number)[]) => string

/**
 * React Compiler-compatible i18n hook backed by an immutable `useSyncExternalStore` snapshot.
 */
export function useI18n() {
  const snap = useSyncExternalStore(i18n.subscribe, i18n.getSnapshot)

  const t: TranslateFn = (key, fallback, ...args) => {
    let text = snap.translations[key] ?? fallback ?? key
    for (const arg of args) {
      text = text.replace('{}', String(arg))
    }
    return text
  }

  return {
    t,
    lang: snap.lang,
    savedLang: snap.savedLang,
    availableLangs: snap.availableLangs,
  }
}
