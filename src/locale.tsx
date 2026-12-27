import { createContext, useContext, useLayoutEffect, useState, type ReactNode } from 'react'
import { ar, en } from './copy'
import type { Account, Language } from './model'

const storageKey = 'manager-language'
const LanguageContext = createContext<Language>('en')

function createLocale(language: Language, text: typeof en) {
  const tag = language === 'ar' ? 'ar-SA-u-ca-gregory' : 'en'
  const date = new Intl.DateTimeFormat(tag, { dateStyle: 'medium', timeStyle: 'short' })
  const number = new Intl.NumberFormat(tag)
  const percent = new Intl.NumberFormat(tag, { style: 'percent' })
  const duration = (unit: string) => new Intl.NumberFormat(tag, { style: 'unit', unit, unitDisplay: 'long' })
  const units = { day: duration('day'), hour: duration('hour'), minute: duration('minute') }
  const direction = language === 'ar' ? 'rtl' : 'ltr'
  return {
    text, language, direction,
    date: (timestamp: number | null) => timestamp ? date.format(timestamp * 1000) : text.never,
    number: (value: number) => number.format(value),
    percent: (value: number) => percent.format(value / 100),
    quota: (value: number, unit: keyof typeof units) =>
      text.usage.quota(language === 'ar' ? units[unit].format(value) : number.format(value), unit),
    decimal: (value: string) => language === 'ar'
      ? value.replace(/[0-9.]/g, character => character === '.' ? '٫' : number.format(Number(character)))
      : value,
    accountStatus: (account: Account) =>
      account.status === 'running' && !account.visible ? text.status.hidden : text.status[account.status],
  }
}

const locales = { en: createLocale('en', en), ar: createLocale('ar', ar) }

export function InterfaceLanguage({ saved, children }: { saved?: Language; children: ReactNode }) {
  const [cached] = useState<Language>(() => localStorage.getItem(storageKey) === 'ar' ? 'ar' : 'en')
  const language = saved ?? cached
  const { direction, text } = locales[language]
  useLayoutEffect(() => {
    document.documentElement.lang = language
    document.documentElement.dir = direction
    document.title = text.title
    if (saved) localStorage.setItem(storageKey, saved)
  }, [direction, language, saved, text.title])
  return <LanguageContext.Provider value={language}>{children}</LanguageContext.Provider>
}

export const useLocale = () => locales[useContext(LanguageContext)]
