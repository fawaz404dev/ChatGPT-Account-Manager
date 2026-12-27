import { invoke } from '@tauri-apps/api/core'
import { ExternalLink, Power } from 'lucide-react'
import { useEffect, useRef, useState, type KeyboardEvent } from 'react'
import { Avatar } from './Accounts'
import { desktop, useManager } from './bridge'
import { InterfaceLanguage, useLocale } from './locale'
import { InterfaceMotion } from './interfaceMotion'

type TrayAction = { type: 'show' | 'quit' } | { type: 'open'; id: string }

export function TrayMenu() {
  const manager = useManager()
  return <InterfaceLanguage saved={manager.state?.preferences.language}>
    <InterfaceMotion reduce={manager.state?.preferences.reduceMotion}><TrayPanel {...manager} /></InterfaceMotion>
  </InterfaceLanguage>
}

function TrayPanel({ state, failure }: ReturnType<typeof useManager>) {
  const { text, accountStatus } = useLocale()
  const panel = useRef<HTMLElement>(null)
  const [failed, setFailed] = useState(false)
  const [focused, setFocused] = useState(() => document.hasFocus())
  const theme = state?.preferences.theme ?? 'system'

  useEffect(() => {
    const colors = matchMedia('(prefers-color-scheme: dark)')
    const apply = () => {
      const dark = theme === 'dark' || (theme === 'system' && colors.matches)
      document.documentElement.dataset.theme = dark ? 'dark' : 'light'
    }
    apply()
    colors.addEventListener('change', apply)
    return () => {
      colors.removeEventListener('change', apply)
    }
  }, [theme])

  useEffect(() => {
    const focus = () => {
      setFocused(true)
      setFailed(false)
      panel.current?.querySelector('button')?.focus()
    }
    const blur = () => setFocused(false)
    addEventListener('focus', focus)
    addEventListener('blur', blur)
    return () => {
      removeEventListener('focus', focus)
      removeEventListener('blur', blur)
    }
  }, [])

  function navigate(event: KeyboardEvent<HTMLElement>) {
    if (event.key === 'Escape') {
      event.preventDefault()
      void desktop.hide()
      return
    }
    if (!['ArrowUp', 'ArrowDown', 'Home', 'End'].includes(event.key)) return
    event.preventDefault()
    const buttons = Array.from(panel.current!.querySelectorAll<HTMLButtonElement>('button:enabled'))
    const index = buttons.indexOf(document.activeElement as HTMLButtonElement)
    const target = event.key === 'Home' ? 0 : event.key === 'End' ? buttons.length - 1
      : (index + (event.key === 'ArrowDown' ? 1 : -1) + buttons.length) % buttons.length
    buttons[target]?.focus()
  }

  async function act(action: TrayAction) {
    try {
      await invoke('tray_action', { action })
    } catch {
      setFailed(true)
    }
  }

  return <nav className="tray-panel" ref={panel} aria-label={text.title} data-focused={focused}
    onKeyDown={navigate} onContextMenu={event => event.preventDefault()}>
    <button className="tray-action" onClick={() => act({type: 'show'})}>
      <ExternalLink className="directional" />{text.tray.open}
    </button>
    {(!!state?.accounts.length || failed || failure) && <div className="tray-accounts">
      {(failed || failure) && <p role="alert">{text.faults[failure ?? 'tray']}</p>}
      {state?.accounts.map(account => <button key={account.id} className="tray-account"
        disabled={(!!state.refreshingUsage && !state.automaticUsage) ||
          (account.status !== 'running' && (account.status !== 'closed' || !!state.compatibility))}
        onClick={() => act({type: 'open', id: account.id})}>
        <Avatar account={account} />
        <span><strong><bdi>{account.name}</bdi></strong><small>{accountStatus(account)}</small></span>
      </button>)}
    </div>}
    <button className="tray-action" disabled={!!state?.refreshingUsage} onClick={() => act({type: 'quit'})}>
      <Power />{text.tray.quit}
    </button>
  </nav>
}
