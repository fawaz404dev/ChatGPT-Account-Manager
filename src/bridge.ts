import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { useCallback, useEffect, useRef, useState } from 'react'
import { en } from './copy'
import type { Action, Fault, Notice, Snapshot } from './model'

export const desktop = getCurrentWindow()
export const managerReady = () => invoke('manager_ready')
export type Send = (action: Action) => Promise<boolean>
type Feedback = { code: Fault; error: true } | { code: Notice; error: false }
const isFault = (code: string): code is Fault => Object.hasOwn(en.faults, code)

export function useManager() {
  const [state, setState] = useState<Snapshot>()
  const [toast, setToast] = useState<Feedback>()
  const [failure, setFailure] = useState<Fault>()
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined)
  const notify = useCallback((code: Fault | Notice) => {
    const error = isFault(code)
    clearTimeout(timer.current)
    setToast(error ? { code, error: true } : { code, error: false })
    timer.current = setTimeout(() => setToast(undefined), error ? 9000 : 3500)
  }, [])

  const send: Send = useCallback(async (action: Action) => {
    if (action.type === 'open' || action.type === 'retrySwitch' || action.type === 'add' || action.type === 'refreshUsage') setToast(undefined)
    try {
      const notice = await invoke<Notice | Fault | null>('dispatch', { action })
      if (notice) notify(notice)
      return true
    } catch (reason) {
      const code = typeof reason === 'string' && isFault(reason) ? reason : 'connection'
      if (action.type === 'sync') setFailure(code)
      else notify(code)
      return false
    }
  }, [notify])

  useEffect(() => {
    let active = true
    const listeners = [
      listen<Snapshot>('accounts', ({ payload }) => { if (active) setState(payload) }),
      listen<Fault>('fault', ({ payload }) => { if (active) notify(payload) }),
      listen<Notice>('notice', ({ payload }) => { if (active) notify(payload) }),
    ]
    Promise.all(listeners).then(() => {
      if (active) return send({ type: 'sync' })
    }).catch(() => setFailure('connection'))
    return () => {
      active = false
      clearTimeout(timer.current)
      for (const listener of listeners) void listener.then(stop => stop()).catch(() => {})
    }
  }, [send, notify])

  return { state, send, toast, failure, dismiss: () => setToast(undefined) }
}
