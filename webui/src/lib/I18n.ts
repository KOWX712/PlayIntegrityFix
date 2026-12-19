import { LOCAL_STORAGE_LANG_KEY } from '../constant'

const rtlLang = [
  'ar',
  'fa',
  'he',
  'ur',
  'ps',
  'sd',
  'ku',
  'yi',
  'dv',
]

interface TranslationMap {
  [key: string]: string
}

export interface I18nSnapshot {
  rev: number
  lang: string
  savedLang: string
  availableLangs: Record<string, string>
  translations: TranslationMap
}

/**
 * I18n service class managing translations, system auto-detection, and manual language override.
 */
export class I18n {
  private translations: TranslationMap = {}
  private baseTranslations: TranslationMap = {}
  private languagesMap: Record<string, string> = { en: 'English' }
  private listeners = new Set<() => void>()
  private revision = 0
  private snapshot: I18nSnapshot = {
    rev: 0,
    lang: 'en',
    savedLang: 'system',
    availableLangs: { en: 'English' },
    translations: {},
  }

  lang = 'en'

  constructor() {
    (window as unknown as { loadTranslations: (lang?: string) => Promise<void> }).loadTranslations =
      this.loadTranslations.bind(this)
    this.snapshot = this.buildSnapshot()
  }

  private buildSnapshot(): I18nSnapshot {
    return {
      rev: this.revision,
      lang: this.lang,
      savedLang: this.getSavedLanguage(),
      availableLangs: { ...this.languagesMap },
      translations: { ...this.translations },
    }
  }

  subscribe = (cb: () => void): (() => void) => {
    this.listeners.add(cb)
    return () => this.listeners.delete(cb)
  }

  getSnapshot = (): I18nSnapshot => this.snapshot

  private notify(): void {
    this.revision += 1
    this.snapshot = this.buildSnapshot()
    this.listeners.forEach(cb => cb())
  }

  getAvailableLanguages(): Record<string, string> {
    return { ...this.languagesMap }
  }

  getSavedLanguage(): string {
    try {
      return localStorage.getItem(LOCAL_STORAGE_LANG_KEY) || 'system'
    } catch {
      return 'system'
    }
  }

  async setLanguage(selection: string): Promise<void> {
    try {
      if (selection === 'system') {
        localStorage.removeItem(LOCAL_STORAGE_LANG_KEY)
      } else {
        localStorage.setItem(LOCAL_STORAGE_LANG_KEY, selection)
      }
    } catch { /* ignore storage failure */ }

    await this.loadTranslations(selection === 'system' ? undefined : selection)
  }

  private parseTranslationsXML(xmlText: string): TranslationMap {
    const parser = new DOMParser()
    const xmlDoc = parser.parseFromString(xmlText, 'text/xml')
    const strings = xmlDoc.getElementsByTagName('string')
    const translations: TranslationMap = {}

    for (let i = 0; i < strings.length; i++) {
      const string = strings[i]
      const name = string.getAttribute('name')
      const value = string.textContent
      if (name) translations[name] = value ?? ''
    }

    return translations
  }

  private async loadLanguageCatalog(): Promise<void> {
    try {
      const res = await fetch('./locales/languages.json')
      const data = (await res.json()) as Record<string, string>
      if (data && typeof data === 'object') {
        this.languagesMap = data
      }
    } catch { /* keep default */ }
  }

  private detectSystemLanguage(): string {
    const userLang = navigator.language || (navigator as { userLanguage?: string }).userLanguage || 'en'
    const langCode = userLang.split('-')[0]
    const codes = Object.keys(this.languagesMap)

    if (codes.includes(userLang)) return userLang
    if (codes.includes(langCode)) return langCode
    return 'en'
  }

  async loadTranslations(explicitLang?: string): Promise<void> {
    try {
      await this.loadLanguageCatalog()

      const baseResponse = await fetch('./locales/strings/en.xml')
      const baseXML = await baseResponse.text()
      this.baseTranslations = this.parseTranslationsXML(baseXML)

      const saved = this.getSavedLanguage()
      const resolved =
        explicitLang ??
        (saved !== 'system' && saved in this.languagesMap ? saved : this.detectSystemLanguage())

      this.lang = resolved

      if (resolved !== 'en') {
        const response = await fetch(`./locales/strings/${resolved}.xml`)
        const userXML = await response.text()
        const userTranslations = this.parseTranslationsXML(userXML)
        this.translations = { ...this.baseTranslations, ...userTranslations }
      } else {
        this.translations = { ...this.baseTranslations }
      }

      const isRTL = rtlLang.includes(resolved.split('-')[0])
      document.documentElement.setAttribute('dir', isRTL ? 'rtl' : 'ltr')
    } catch {
      this.translations = { ...this.baseTranslations }
    }
    this.notify()
  }

  t(key: string, fallback?: string, ...args: (string | number)[]): string {
    let text = this.translations[key] ?? fallback ?? key
    for (const arg of args) {
      text = text.replace('{}', String(arg))
    }
    return text
  }
}

export const i18n = new I18n()
