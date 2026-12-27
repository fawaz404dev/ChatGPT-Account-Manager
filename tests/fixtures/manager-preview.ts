import { expect, type Page } from '@playwright/test'
import type { Snapshot, Action, Fault, Language, Preferences } from '../../src/model'

export const avatarEndpoint = 'https://avater-maker.com/api/avatar?**'
export const newAvatarSeed = '93f1c69c-25da-44ee-88bd-ff401fec7da0'

export async function mockAvatar(page: Page) {
  await page.route(avatarEndpoint, route => route.fulfill({
    contentType: 'image/svg+xml',
    headers: { 'access-control-allow-origin': '*' },
    body: '<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128"><circle cx="64" cy="64" r="64" fill="teal"/></svg>',
  }))
}

export async function app(page: Page, count = 0, compatibility: Fault | null = null, language: Language = 'en', surface = 'main', withUsage = false, demo?: { names: string[]; theme: Preferences['theme'] }) {
  const state: Snapshot = {
    accounts: Array.from({length: count}, (_, i) => ({
      name: demo?.names[i] ?? (i === 0 ? 'Personal' : i === 1 ? 'Work' : 'Profile ' + i), id: String(i),
      email: i === 1 ? (demo ? 'studio@example.org' : 'work@example.org') : '', color: i % 6,
      avatarSeed: `00000000-0000-4000-8000-${String(i).padStart(12, '0')}`,
      visible: i === 1, status: i === 1 ? 'running' : 'closed',
      lastOpened: i === 1 || (demo && i === 0) ? 1765501111 : null, setup: i === 1 || (demo && i === 0) ? 'userConfirmed' : 'required',
      usage: withUsage && i < 3 ? {
        fetchedAt: 1765501111,
        primary: {remainingPercent: [82, 13, 0][i], durationMinutes: 300, resetsAt: 1765504711},
        secondary: {remainingPercent: [94, 67, 42][i], durationMinutes: 10080, resetsAt: null},
        credits: {balance: i === 0 ? '12.50' : '0', hasCredits: i === 0, unlimited: false},
      } : null,
    })),
    archived: [], selected: count > 1 ? '1' : null, version: compatibility === 'missing' ? null : '26.1218.6710.0',
    lastOpened: null, progress: null, failedTarget: null,
    refreshingUsage: null, automaticUsage: false, usageFailures: {},
    compatibility, error: null,
    preferences: {
      theme: demo?.theme ?? 'light', language, launchWithWindows: false, minimizeToTray: false, closeToTray: false,
      reopenLast: false, reduceMotion: false, confirmDeletion: true, usageRefreshSeconds: 0,
    },
  }
  await page.addInitScript(({ snapshot, newAvatarSeed, surface }) => {
    const callbacks = new Map<number, (e: unknown) => void>()
    const events = new Map<string, number>()
    let sequence = 0
    const bridge = {
      metadata: { currentWindow: {label: surface} },
      transformCallback: (cb: (e: unknown) => void) => { callbacks.set(++sequence, cb); return sequence },
      invoke: async (cmd: string, args: {event: string; handler: number; action: Action; link?: string}) => {
        if (cmd === 'plugin:event|listen') { events.set(args.event, args.handler); return args.handler }
        if (cmd === 'tray_action') { Object.assign(window, { trayChoice: args.action }); return null }
        if (cmd === 'open_developer_link') { Object.assign(window, { developerLink: args.link }); return true }
        if (cmd !== 'dispatch') return false
        const action = args.action
        const record = 'id' in action ? snapshot.accounts.find(a => a.id === action.id) : undefined
        if (record && (action.type === 'importLibrary' || action.type === 'unlinkLibrary')) record.linked = action.type === 'importLibrary'
        if (action.type === 'save') snapshot.preferences = action.preferences
        if (action.type === 'add') {
          snapshot.accounts.push({ ...action, id: 'new', avatarSeed: newAvatarSeed, status: 'launching', visible: false, setup: 'required', lastOpened: null, usage: null })
          snapshot.progress = {phase: 'waitingForWindow', target: 'new', source: null, queued: null}
        }
        if (action.type === 'retrySwitch' && snapshot.failedTarget) {
          const id = snapshot.failedTarget
          snapshot.failedTarget = null
          snapshot.progress = {phase: 'closing', target: id, source: snapshot.selected, queued: null}
        }
        if (action.type === 'open' && record) {
          if (snapshot.progress) snapshot.progress.queued = action.id
          else {
            snapshot.failedTarget = null
            snapshot.progress = {phase: 'closing', target: action.id, source: snapshot.selected, queued: null}
            record.status = 'launching'
          }
        }
        if (action.type === 'cancelSwitch') {
          snapshot.progress = null
          snapshot.accounts.forEach(a => { if (a.status === 'launching') a.status = 'closed' })
        }
        if (action.type === 'confirmSignIn' && record) record.setup = 'userConfirmed'
        if (action.type === 'requireSignIn' && record) record.setup = 'loginRequired'
        if (action.type === 'refreshUsage' && record) {
          snapshot.refreshingUsage = record.id
          delete snapshot.usageFailures[record.id]
        }
        if (action.type === 'edit' && record) Object.assign(record, action)
        if (action.type === 'changeAvatar' && record) record.avatarSeed = newAvatarSeed
        if (action.type === 'reorder') snapshot.accounts.sort((a,b) => action.ids.indexOf(a.id) - action.ids.indexOf(b.id))
        if (action.type === 'archive' && record) {
          snapshot.archived.push(record)
          snapshot.accounts = snapshot.accounts.filter(a => a !== record)
        }
        if (action.type === 'restore') {
          snapshot.accounts.push(...snapshot.archived)
          snapshot.archived = []
        }
        if (action.type === 'delete' && record && action.confirmed) snapshot.accounts = snapshot.accounts.filter(a => a !== record)
        if (action.type === 'check') snapshot.compatibility = null
        callbacks.get(events.get('accounts')!)?.({ payload: structuredClone(snapshot) })
        return action.type === 'changeAvatar' ? 'avatarChanged' : null
      },
    }
    Object.assign(window, { __TAURI_INTERNALS__: bridge, finishUsage: (failed = false) => {
      const record = snapshot.accounts.find(a => a.id === snapshot.refreshingUsage)
      if (record && failed) snapshot.usageFailures[record.id] = 'usageUnavailable'
      if (record && !failed) record.usage = {
        fetchedAt: (record.usage?.fetchedAt ?? 1765501051) + 60,
        primary: { remainingPercent: 38, durationMinutes: 300, resetsAt: null },
        secondary: { remainingPercent: 90, durationMinutes: 10080, resetsAt: null },
        credits: { balance: '0', hasCredits: false, unlimited: false },
      }
      snapshot.refreshingUsage = null
      callbacks.get(events.get('accounts')!)?.({ payload: structuredClone(snapshot) })
    }, switchPhase: (phase: NonNullable<Snapshot['progress']>['phase']) => {
      if (!snapshot.progress) throw Error('No operation in progress')
      snapshot.progress.phase = phase
      callbacks.get(events.get('accounts')!)?.({ payload: structuredClone(snapshot) })
    }, finishSwitch: (failed = false) => {
      const id = snapshot.progress?.queued ?? snapshot.progress?.target
      snapshot.progress = null
      snapshot.failedTarget = failed ? id ?? null : null
      snapshot.selected = failed ? null : id ?? null
      snapshot.accounts.forEach(a => {
        a.visible = a.id === snapshot.selected
        a.status = a.visible ? 'running' : 'closed'
        if (a.visible) {
          a.lastOpened = 1765501111
          if (a.setup === 'required') a.setup = 'awaitingSignIn'
        }
      })
      callbacks.get(events.get('accounts')!)?.({ payload: structuredClone(snapshot) })
    } })
    Object.assign(window, { __TAURI_EVENT_PLUGIN_INTERNALS__: {
      unregisterListener: (_: string, id: number) => callbacks.delete(id),
    } })
  }, { snapshot: state, newAvatarSeed, surface })
  await page.goto('/')
  await expect(page.locator(surface === 'main' ? '.shell' : '.tray-panel')).toBeVisible()
}
