import type { en } from './copy'

export type Language = 'en' | 'ar'
export type Theme = 'light' | 'dark' | 'system'
export interface Preferences {
  theme: Theme
  language: Language
  launchWithWindows: boolean
  closeToTray: boolean
  minimizeToTray: boolean
  reopenLast: boolean
  reduceMotion: boolean
  confirmDeletion: boolean
  usageRefreshSeconds: number
}
export type Status = 'closed' | 'running' | 'launching' | 'closing' | 'attention' | 'unknown'
export type Setup = 'required' | 'awaitingSignIn' | 'userConfirmed' | 'loginRequired'
export type Progress = {
  phase: keyof typeof en.phases
  target: string | null
  source: string | null
  queued: string | null
}
export type UsageWindow = {
  remainingPercent: number
  durationMinutes: number | null
  resetsAt: number | null
}
export type UsageSample = {
  fetchedAt: number
  primary: UsageWindow | null
  secondary: UsageWindow | null
  credits: { balance: string | null; hasCredits: boolean | null; unlimited: boolean } | null
}
export type Account = {
  linked?: boolean
  id: string
  name: string
  email: string
  color: number
  avatarSeed: string
  status: Status
  visible: boolean
  lastOpened: number | null
  setup: Setup
  usage: UsageSample | null
}
export type Snapshot = {
  accounts: Account[]
  archived: Account[]
  selected: string | null
  lastOpened: string | null
  progress: Progress | null
  failedTarget: string | null
  preferences: Preferences
  version: string | null
  compatibility: Fault | null
  error: Fault | null
  refreshingUsage: string | null
  automaticUsage: boolean
  usageFailures: Record<string, Fault>
}
export type Action =
  | { type: 'sync' | 'check' | 'install' | 'cancelSwitch' | 'retrySwitch' }
  | { type: 'add'; name: string; email: string; color: number }
  | { type: 'edit'; id: string; name: string; email: string; color: number }
  | { type: 'unlinkLibrary' | 'importLibrary' | 'open' | 'close' | 'archive' | 'restore' | 'confirmSignIn' | 'requireSignIn' | 'refreshUsage' | 'changeAvatar'; id: string }
  | { type: 'delete'; id: string; confirmed: true }
  | { type: 'reorder'; ids: string[] }
  | { type: 'save'; preferences: Preferences }

export type Panel =
  | { type: 'add' | 'settings' | 'help' | 'history' | 'developer' }
  | { type: 'rename' | 'edit' | 'remove' | 'library' | 'confirm'; account: Account }

export type Fault = keyof typeof en.faults
export type Notice = keyof typeof en.notices
export const busy = (account: Account) => account.status === 'launching' || account.status === 'closing'
export const initials = (name: string) => {
  const words = name.trim().split(/\s+/)
  const first = Array.from(words[0])[0] ?? ''
  const last = words.length > 1 ? Array.from(words.at(-1)!)[0] : ''
  return (first + last).toLocaleUpperCase()
}
export function filterAccounts(accounts: Account[], search: string) {
  const query = search.trim().toLocaleLowerCase()
  return accounts.filter(a => a.name.toLocaleLowerCase().includes(query) || a.email.toLocaleLowerCase().includes(query))
}
export function reorder(accounts: Account[], source: string, target: string) {
  const ids = accounts.map(a => a.id)
  const from = ids.indexOf(source)
  const to = ids.indexOf(target)
  if (from < 0 || to < 0 || from === to) return null
  ids.splice(from, 1)
  ids.splice(to, 0, source)
  return ids
}
