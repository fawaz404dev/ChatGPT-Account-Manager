import { useEffect, useRef, useState } from 'react'
import { AnimatePresence, motion } from 'motion/react'
import { AlertTriangle, Check, CircleCheck, CircleDashed, CircleHelp, Download, MousePointer2, Plus, RefreshCw, Users, X } from 'lucide-react'
import { Accounts } from './Accounts'
import { Dialogs } from './Dialogs'
import { TakwedMark } from './Developer'
import { SwitchActivity, useSwitchActivity } from './SwitchActivity'
import { TitleBar } from './TitleBar'
import { TextMenus } from './TextMenu'
import { desktop, managerReady, useManager, type Send } from './bridge'
import type { Panel, Snapshot } from './model'
import { InterfaceLanguage, useLocale } from './locale'
import { easeOut, InterfaceMotion, RevealValue, useQuietMotion } from './interfaceMotion'
import art from './assets/profiles.webp'

function Overview({ state }: { state: Snapshot }) {
  const { text, number } = useLocale()
  const selected = state.accounts.find(a => a.id === state.selected)
  const running = state.accounts.filter(a => a.status === 'running' || (a.status === 'closing' && a.visible)).length
  return <div className="overview">
    <div><span><Users key={state.accounts.length} className="overview-glyph" /></span><div><small>{text.total}</small>
      <strong><RevealValue value={state.accounts.length}>{number(state.accounts.length)}</RevealValue></strong></div></div>
    <div><span><CircleDashed key={running} className="overview-glyph" /></span><div><small>{text.running}</small>
      <strong><RevealValue value={running}>{number(running)}</RevealValue></strong></div></div>
    <div><span><MousePointer2 key={selected?.id ?? 'none'} className="overview-glyph directional" /></span><div><small>{text.selected}</small>
      <strong title={selected?.name}><RevealValue value={selected?.id ?? 'none'}><bdi>{selected?.name ?? text.none}</bdi></RevealValue></strong></div></div>
  </div>
}

function Empty({ state, send, add }: { state: Snapshot; send: Send; add: () => void }) {
  const { text } = useLocale()
  const issue = state.compatibility ?? state.error
  return <div className="empty">
    {issue ? <>
      <span className="empty-icon warn"><AlertTriangle /></span>
      <h2>{text.faults[issue]}</h2>
      {state.version && <p>{text.installedVersion(state.version)}</p>}
      <div className="flex gap-3">
        {issue === 'missing' && <button className="primary" onClick={() => send({ type: 'install' })}><Download />{text.install}</button>}
        <button className="secondary" onClick={() => send({ type: 'check' })}><RefreshCw />{text.checkAgain}</button>
      </div>
    </> : <>
      <span className="empty-icon"><Users /></span>
      <h2>{text.emptyTitle}</h2>
      <p>{text.emptyDescription}</p>
      <button className="primary" onClick={add}><Plus />{text.firstAccount}</button>
    </>}
  </div>
}

function Activity({ state, send, show }: { state: Snapshot; send: Send; show: (p: Panel) => void }) {
  const op = state.progress
  const { flight, complete } = useSwitchActivity(op, state.accounts, state.selected, state.failedTarget)
  const canCancel = op?.target && !['importing', 'waitingForWindow', 'verifying'].includes(op.phase)
  const next = state.accounts.find(a => a.id === op?.queued)
  return <>
    {flight && <SwitchActivity flight={flight} complete={complete} next={next}
      cancel={canCancel ? () => void send({type: 'cancelSwitch'}) : undefined} />}
    {!op && <ActivityNotice state={state} send={send} show={show} />}
  </>
}

function ActivityNotice({ state, send, show }: { state: Snapshot; send: Send; show: (p: Panel) => void }) {
  const { text } = useLocale()
  const selected = state.accounts.find(a => a.id === state.selected)
  const name = (id: string | null) => state.accounts.find(a => a.id === id)?.name
  if (state.failedTarget) return <div className="banner" role="status">
    <AlertTriangle /><span>{text.failedOpen(name(state.failedTarget) ?? text.selected)}</span>
    <button onClick={() => send({type:'retrySwitch'})}>{text.retry}</button>
  </div>
  if (selected?.visible && selected.setup !== 'userConfirmed') return <div className="banner activity" role="status">
    <span>{text.finishSignIn(selected.name)}</span>
    <button onClick={() => show({type:'confirm', account:selected})}>{text.confirmSignIn}</button>
  </div>
  return null
}

export function App() {
  const manager = useManager()
  return <InterfaceLanguage saved={manager.state?.preferences.language}>
    <InterfaceMotion reduce={manager.state?.preferences.reduceMotion}>
      <TextMenus><ManagerWindow {...manager} /></TextMenus>
    </InterfaceMotion>
  </InterfaceLanguage>
}

function ManagerWindow({ state, send, toast, failure, dismiss }: ReturnType<typeof useManager>) {
  const { text } = useLocale()
  const quiet = useQuietMotion()
  const [panel, setPanel] = useState<Panel>()
  const [query, setQuery] = useState('')
  const [searching, setSearching] = useState(false)
  const [systemDark, setSystemDark] = useState(matchMedia('(prefers-color-scheme: dark)').matches)
  const [savingHeader, setSavingHeader] = useState(false)
  const ready = Boolean(state || failure)
  const theme = state?.preferences.theme ?? 'system'
  const dark = theme === 'dark' || (theme === 'system' && systemDark)
  const issue = state?.compatibility ?? state?.error
  const show = (p: Panel) => { dismiss(); setPanel(p) }
  const shown = useRef(false)

  useEffect(() => {
    const darkMode = matchMedia('(prefers-color-scheme: dark)')
    const darkChange = () => setSystemDark(darkMode.matches)
    darkMode.addEventListener('change', darkChange)
    return () => darkMode.removeEventListener('change', darkChange)
  }, [])

  useEffect(() => {
    document.documentElement.dataset.theme = dark ? 'dark' : 'light'
    void desktop.setTheme(theme === 'system' ? null : theme)
    if (ready && !shown.current) {
      shown.current = true
      void managerReady()
    }
  }, [dark, theme, ready])

  useEffect(() => {
    if (searching) document.getElementById('search')?.focus()
  }, [searching])
  useEffect(() => {
    if (!state || panel) return
    const keydown = (e: KeyboardEvent) => {
      const manualUsage = state.refreshingUsage && !state.automaticUsage
      if (e.defaultPrevented || document.querySelector('dialog[open]')) return
      if (e.ctrlKey && (e.code === 'KeyN' || e.key.toLowerCase() === 'n') && !issue && !state.progress && !manualUsage) {
        e.preventDefault()
        show({ type: 'add' })
      } else if (e.ctrlKey && (e.code === 'KeyF' || e.key.toLowerCase() === 'f') && state.accounts.length) {
        e.preventDefault()
        setSearching(true)
        document.getElementById('search')?.focus()
      } else if (e.key === 'Enter' && state.selected && !manualUsage && e.target === document.body) {
        void send({ type: 'open', id: state.selected })
      } else if (e.key === 'Escape' && state.progress?.target && !['importing','waitingForWindow','verifying'].includes(state.progress.phase)) {
        void send({type:'cancelSwitch'})
      } else if (e.key === 'Escape' && searching) {
        setSearching(false)
        setQuery('')
      }
    }
    window.addEventListener('keydown', keydown)
    return () => window.removeEventListener('keydown', keydown)
  }, [panel, state, searching, issue, send])

  if (!state) return <><TitleBar dark={dark} />{failure && <p role="alert" className="fatal">{text.faults[failure]}</p>}</>
  const settings = () => show({ type: 'settings' })
  const { preferences } = state
  async function updateHeader(change: Partial<typeof preferences>) {
    setSavingHeader(true)
    await send({ type: 'save', preferences: { ...preferences, ...change } })
    setSavingHeader(false)
  }
  const nextLanguage = preferences.language === 'ar' ? 'en' : 'ar'
  const notification = toast && (toast.error ? text.faults[toast.code] : text.notices[toast.code])
  return <div className="shell">
    <TitleBar dark={dark} saving={savingHeader} onTheme={() => updateHeader({theme: dark ? 'light' : 'dark'})}
      onSettings={settings} nextLanguage={nextLanguage} onLanguage={() => updateHeader({language: nextLanguage})} />
    <main>
      <div className="hero flex items-center justify-between">
        <div>
          <h1>{text.heroLead} <span className="hero-accent">{text.heroAccent}</span></h1>
          <p>{text.heroDescription}</p>
        </div>
        <div className="hero-art" aria-hidden>
          <div className="hero-orbits" />
          <img src={art} alt="" draggable={false} />
          {state.selected && <span key={state.selected} className="hero-signal" />}
        </div>
      </div>
      <Overview state={state} />
      <Activity state={state} show={show} send={send} />
      {state.accounts.length ? <>
        {issue && <div className="banner"><AlertTriangle /><span>{text.faults[issue]}</span>
          <button onClick={() => send({ type: 'check' })}>{text.checkAgain}</button></div>}
        <Accounts state={state} show={show} query={query} searching={searching} setQuery={setQuery} send={send} reduced={quiet} />
      </> : !state.progress && <Empty state={state} send={send} add={() => show({ type: 'add' })} />}
    </main>
    <footer className="flex items-center">
      <button className="detection" title={text.checkDesktopAgain} onClick={() => send({ type: 'check' })}>
        {issue ? <AlertTriangle className="footer-glyph" /> : <CircleCheck className="footer-glyph" />}
        {issue ? text.checkDesktop : text.desktopDetected}
      </button>
      {state.version && <bdi className="version">{state.version}</bdi>}
      <button className="help" onClick={() => show({ type: 'help' })}><CircleHelp />{text.about}</button>
      <button className="developer-credit" title={text.developer.credit} aria-label={text.developer.credit}
        onClick={() => show({ type: 'developer' })}><TakwedMark /><span>{text.developer.credit}</span></button>
    </footer>
    <AnimatePresence initial={false} mode="wait">
      {panel && <Dialogs key={panel.type} state={state} panel={panel} show={show} close={() => setPanel(undefined)} send={send} error={toast?.error ? notification : undefined} />}
    </AnimatePresence>
    <AnimatePresence initial={false} mode="wait">
      {toast && !panel && <motion.div key={toast.code} className="toast" role={toast.error ? 'alert' : 'status'}
        data-error={toast.error} initial={quiet ? false : {opacity: 0, y: 10, scale: .98}}
        animate={{opacity: 1, y: 0, scale: 1}}
        exit={quiet ? undefined : {opacity: 0, y: 5, transition: {duration: .12}}}
        transition={{duration: quiet ? 0 : .24, ease: easeOut}}>
        {toast.error ? <AlertTriangle /> : <Check className="toast-glyph" />}
        <div>{notification}{toast.error && <details><summary>{text.technicalDetails}</summary>{text.code} <bdi>{toast.code}</bdi></details>}</div>
        <button aria-label={text.dismissNotification} onClick={dismiss}><X /></button>
      </motion.div>}
    </AnimatePresence>
  </div>
}
