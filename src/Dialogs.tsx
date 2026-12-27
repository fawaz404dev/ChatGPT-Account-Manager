import { createContext, useContext, useEffect, useRef, useState, type ReactNode, type FormEvent } from 'react'
import { motion, useIsPresent } from 'motion/react'
import { Check, ChevronRight, CircleHelp, Languages, Monitor, Moon, Plus, RefreshCw, RotateCcw, Sun, X } from 'lucide-react'
import type { Send } from './bridge'
import { busy, type Account, type Panel, type Preferences, type Snapshot } from './model'
import { useLocale } from './locale'
import { easeOut, useQuietMotion } from './interfaceMotion'
import { Avatar } from './Accounts'
import { DeveloperSection, TakwedMark } from './Developer'
import { version as managerVersion } from '../package.json'

type DialogProps = {
  error?: string
  state: Snapshot
  panel: Panel
  show: (panel: Panel) => void
  close: () => void
  send: Send
}

const DialogError = createContext<string | undefined>(undefined)

function Dialog({ title, children, close, className }: { title: string; children: ReactNode; close: () => void; className?: string }) {
  const { text } = useLocale()
  const quiet = useQuietMotion()
  const present = useIsPresent()
  const error = useContext(DialogError)
  const ref = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const dialog = ref.current!
    dialog.showModal()
    dialog.querySelector<HTMLElement>('[data-initial]')?.focus()
    return () => dialog.close()
  }, [])
  return <motion.dialog ref={ref} className={className} aria-labelledby="dialog-title" data-exiting={!present}
    initial={quiet ? false : {opacity: 0, y: 12, scale: .978}}
    animate={{opacity: 1, y: 0, scale: 1}}
    exit={quiet ? undefined : {opacity: 0, y: 7, scale: .991, transition: {duration: .135}}}
    transition={{duration: quiet ? 0 : .26, ease: easeOut}}
    onCancel={event => { event.preventDefault(); if (present) close() }}
    onClick={e => { if (present && e.target === ref.current) close() }}>
    <div className="dialog-body">
      <header className="flex items-center justify-between">
        <h2 id="dialog-title">{title}</h2>
        <button className="tool" aria-label={text.dismiss} onClick={close}><X /></button>
      </header>
      {error && <p className="danger" role="alert">{error}</p>}
      {children}
    </div>
  </motion.dialog>
}

function Editor({ panel, close, send, state }: DialogProps) {
  const { text } = useLocale()
  const account = 'account' in panel ? panel.account : undefined
  const [name, setName] = useState(account?.name ?? '')
  const [email, setEmail] = useState(account?.email ?? '')
  const [color, setColor] = useState(account?.color ?? state.accounts.length % text.colors.length)
  const [saving, setSaving] = useState(false)
  const [invalid, setInvalid] = useState(false)
  const rename = panel.type === 'rename'
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (saving || !name.trim()) return
    if (!event.currentTarget.checkValidity()) {
      setInvalid(true)
      event.currentTarget.querySelector<HTMLInputElement>('input:invalid')?.focus()
      return
    }
    setSaving(true)
    const details = { name: name.trim(), email: email.trim(), color }
    const ok = await send(account ? { type: 'edit', id: account.id, ...details } : { type: 'add', ...details })
    if (ok) close()
    setSaving(false)
  }
  return <Dialog title={!account ? text.addAccount : rename ? text.renameAccount : text.edit} close={close}>
    <form noValidate onSubmit={submit}>
      {!account && <p>{text.signInHint}</p>}
      <label className="field">{text.displayName}
        <input data-initial required maxLength={64} value={name} placeholder={text.nameExample} autoComplete="off"
          onChange={e => setName(e.target.value)} />
      </label>
      {!rename && <>
        <label className="field"><span>{text.email} <span className="muted">{text.optional}</span></span>
          <input type="email" dir="ltr" maxLength={254} value={email} placeholder={text.emailExample} autoComplete="off"
            aria-invalid={invalid || undefined} aria-describedby={invalid ? 'details-error' : undefined}
            onChange={e => { setEmail(e.target.value); setInvalid(false) }} />
        </label>
        {invalid && <p id="details-error" role="alert" className="danger">{text.faults.invalidDetails}</p>}
        <fieldset className="palette">
          <legend>{text.fallbackColor}</legend>
          <div className="flex items-center gap-3">
            {text.colors.map((label, i) => <button key={i} type="button" data-color={i} title={label}
              aria-label={label} aria-pressed={color === i} onClick={() => setColor(i)}>
              {color === i && <Check />}
            </button>)}
          </div>
        </fieldset>
      </>}
      <div className="actions">
        <button type="button" className="secondary" onClick={close}>{text.cancel}</button>
        <button className="primary" disabled={!name.trim() || saving}>
          {!account && <Plus />}{saving ? text.saving : account ? text.save : text.addSignIn}
        </button>
      </div>
    </form>
  </Dialog>
}

function Remove({ account, state, close, send }: DialogProps & { account: Account }) {
  const { text } = useLocale()
  const [deleting, setDeleting] = useState(false)
  const [working, setWorking] = useState(false)
  const current = [...state.accounts, ...state.archived].find(a => a.id === account.id)
  const refreshing = state.refreshingUsage === account.id
  const blocked = !current || current.status !== 'closed' || !!state.progress || refreshing
  async function remove(deleteProfile: boolean) {
    if (working) return
    setWorking(true)
    const ok = await send(deleteProfile
      ? { type: 'delete', id: account.id, confirmed: true }
      : { type: 'archive', id: account.id })
    if (ok) close()
    setWorking(false)
  }
  return <Dialog title={deleting ? text.deleteQuestion : text.remove} close={close}>
    <div className="person"><Avatar account={account} /><strong><bdi>{account.name}</bdi></strong></div>
    <p>{text.onlineSafe}</p>
    {deleting ? <>
      <p>{text.recycleQuestion}</p>
      <div className="actions">
        <button className="secondary" data-initial onClick={() => setDeleting(false)}>{text.back}</button>
        <button className="destructive" disabled={working || blocked} onClick={() => remove(true)}>{text.deleteProfile}</button>
      </div>
    </> : <>
      <button className="choice" data-initial disabled={working || refreshing || !current || busy(current) || current.status === 'running'} onClick={() => remove(false)}>
        <strong>{text.removeManager}</strong>
        <span>{text.keepProfile}</span>
      </button>
      <button className="choice danger" disabled={blocked || working} onClick={() => {
        if (state.preferences.confirmDeletion) setDeleting(true)
        else void remove(true)
      }}>
        <strong>{text.removeDelete}</strong>
        <span>{text.recycleData}</span>
      </button>
      {blocked && <p className="warning">{refreshing ? text.faults.usageBusy : text.quitBeforeRemoval}</p>}
    </>}
  </Dialog>
}

const themes = [['system', Monitor], ['light', Sun], ['dark', Moon]] as const
const switches = ['launchWithWindows', 'minimizeToTray', 'closeToTray', 'reopenLast', 'reduceMotion', 'confirmDeletion'] as const

function Settings({ state, send, close, show }: DialogProps) {
  const { text, number } = useLocale()
  const [pending, setPending] = useState(false)
  const prefs = state.preferences
  async function update(change: Partial<Preferences>) {
    setPending(true)
    const saved = await send({ type: 'save', preferences: { ...prefs, ...change } })
    setPending(false)
    return saved
  }
  return <Dialog title={text.settings} close={close}>
    <fieldset className="language-panel">
      <legend><Languages />{text.language}</legend>
      <div className="themes">
        {(['en', 'ar'] as const).map(language => <button key={language} type="button"
          aria-pressed={prefs.language === language} disabled={pending}
          onClick={() => update({ language })}>{text.languages[language]}</button>)}
      </div>
    </fieldset>
    <div className="themes" role="group" aria-label={text.appearance}>
      {themes.map(([name, Icon]) => <button key={name} aria-pressed={prefs.theme === name} disabled={pending}
        onClick={() => update({ theme: name })}><Icon />{text.theme[name]}</button>)}
    </div>
    <UsageInterval key={prefs.usageRefreshSeconds} seconds={prefs.usageRefreshSeconds} pending={pending}
      save={usageRefreshSeconds => update({ usageRefreshSeconds })} />
    {switches.map(key => <button type="button" className="setting" key={key}
      role="switch" aria-checked={prefs[key]} disabled={pending}
      aria-describedby={key === 'launchWithWindows' && prefs.launchWithWindows ? 'startup-note' : undefined}
      onClick={() => update({ [key]: !prefs[key] })}>
      {text.preferences[key]}<span className="switch" />
    </button>)}
    {prefs.launchWithWindows && <p className="setting-note" id="startup-note">{text.startupNote}</p>}
    {state.archived.length > 0 && <button className="setting" onClick={() => show({ type: 'history' })}>
      {text.removed} ({number(state.archived.length)})<ChevronRight className="directional" />
    </button>}
    <button className="setting" onClick={() => show({ type: 'help' })}>{text.about}<CircleHelp /></button>
  </Dialog>
}

function UsageInterval({ seconds, pending, save }: {
  seconds: number; pending: boolean; save: (seconds: number) => Promise<boolean>
}) {
  const { text, decimal } = useLocale()
  const [draft, setDraft] = useState<string>()
  const [invalid, setInvalid] = useState(false)
  const usage = text.autoUsage

  function commit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const value = (draft ?? String(seconds)).trim().replace(/[٠-٩۰-۹]/g, digit =>
      String(digit.charCodeAt(0) - (digit >= '۰' ? 0x06f0 : 0x0660)))
    const parsed = Number(value)
    if (!/^\d+$/.test(value) || parsed > 4294967295) {
      setInvalid(true)
      return
    }
    void save(parsed).then(saved => { if (saved) setDraft(undefined) })
  }

  return <form className="usage-settings" onSubmit={commit}>
    <h3><RefreshCw />{usage.heading}</h3>
    <label className="field" htmlFor="usage-interval">{usage.seconds}</label>
    <div className="usage-settings-row">
      <input id="usage-interval" inputMode="numeric" autoComplete="off"
        value={draft ?? decimal(String(seconds))} disabled={pending}
        aria-invalid={invalid || undefined} aria-describedby="usage-interval-note"
        onChange={event => { setDraft(event.target.value); setInvalid(false) }} />
      <button className="secondary" disabled={pending || draft === undefined}>{usage.apply}</button>
    </div>
    <p id="usage-interval-note" className={invalid ? 'danger' : undefined} role={invalid ? 'alert' : undefined}>
      {invalid ? usage.invalid : usage.hint}
    </p>
  </form>
}

export function Dialogs(props: DialogProps) {
  return <DialogError.Provider value={props.error}><DialogContent {...props} /></DialogError.Provider>
}

function DialogContent(props: DialogProps) {
  const { text } = useLocale()
  const { state, panel, close, send, show } = props
  switch (panel.type) {
    case 'settings': return <Settings {...props} />
    case 'library': return <Dialog title={text.library} close={close}>
      <div className="person"><Avatar account={panel.account} /><strong><bdi>{panel.account.name}</bdi></strong></div>
      <p>{text.libraryNote}</p>
      <div className="actions">
        <button className="secondary" data-initial onClick={close}>{text.notYet}</button>
        <button className="primary" onClick={async () => {
          if (await send({ type: 'importLibrary', id: panel.account.id })) close()
        }}>{text.libraryOpen}</button>
      </div>
    </Dialog>
    case 'confirm': return <Dialog title={text.confirmSignIn} close={close}>
      <div className="person"><Avatar account={panel.account} /><strong><bdi>{panel.account.name}</bdi></strong></div>
      <p>{text.checkIdentity}</p>
      <p>{text.sessionNote}</p>
      <div className="actions">
        <button className="secondary" onClick={close}>{text.notYet}</button>
        <button className="primary" onClick={async () => {
          if (await send({ type: 'confirmSignIn', id: panel.account.id })) close()
        }}>{text.signedIn}</button>
      </div>
    </Dialog>
    case 'remove': return <Remove {...props} account={panel.account} />
    case 'history': return <Dialog title={text.removed} close={close}>
      {state.archived.map(a => <div className="person" key={a.id}>
        <Avatar account={a} /><strong><bdi>{a.name}</bdi></strong>
        <button className="secondary" onClick={async () => {
          if (await send({ type: 'restore', id: a.id }) && state.archived.length === 1) close()
        }}><RotateCcw />{text.restore}</button>
      </div>)}
      <div className="actions"><button className="secondary" onClick={() => show({ type: 'settings' })}>{text.back}</button></div>
    </Dialog>
    case 'developer': return <Dialog title={text.developer.title} close={close} className="developer-dialog">
      <DeveloperSection />
    </Dialog>
    case 'help': return <Dialog title={text.about} close={close}>
      <p><strong>{text.title} <bdi>{managerVersion}</bdi></strong></p>
      <p>{text.aboutManager}</p>
      <p>{text.aboutRunning}</p>
      {state.version && <p>{text.desktopVersion(state.version)}</p>}
      <button className="developer-about" onClick={() => show({ type: 'developer' })}>
        <TakwedMark /><strong>{text.developer.credit}</strong><ChevronRight className="directional" />
      </button>
      <dl className="shortcuts">
        <dt>{text.shortcuts.add}</dt><dd><bdi dir="ltr">Ctrl + N</bdi></dd>
        <dt>{text.shortcuts.search}</dt><dd><bdi dir="ltr">Ctrl + F</bdi></dd>
        <dt>{text.shortcuts.open}</dt><dd>{text.shortcuts.enter}</dd>
        <dt>{text.shortcuts.navigate}</dt><dd>{text.shortcuts.arrows}</dd>
        <dt>{text.shortcuts.move}</dt><dd>{text.shortcuts.altArrows}</dd>
        <dt>{text.dismiss}</dt><dd>{text.shortcuts.escape}</dd>
      </dl>
    </Dialog>
    default: return <Editor {...props} />
  }
}
