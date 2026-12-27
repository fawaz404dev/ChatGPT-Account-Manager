import { useCallback, useLayoutEffect, useRef, useState, type KeyboardEvent, type MouseEvent } from 'react'
import { AnimatePresence, motion } from 'motion/react'
import { ArrowLeft, ArrowRight, ArrowUpRight, Check, Clock3, Ellipsis, ExternalLink, Image, Pencil, Plus, RefreshCw, Search, ShieldCheck, SlidersHorizontal, Trash2, UserRound, X, XCircle } from 'lucide-react'
import { filterAccounts, initials, reorder, type Account, type Panel, type Snapshot } from './model'
import { useLocale } from './locale'
import { easeOut } from './interfaceMotion'
import type { Send } from './bridge'
import { AccountUsage } from './Usage'

type AvatarAccount = Pick<Account, 'name' | 'color' | 'avatarSeed'>

export function Avatar({ account }: { account: AvatarAccount }) {
  return <AvatarImage key={account.avatarSeed} account={account} />
}

function AvatarImage({ account }: { account: AvatarAccount }) {
  const [image, setImage] = useState<'loading' | 'ready' | 'failed'>('loading')
  const src = `https://avater-maker.com/api/avatar?seed=${encodeURIComponent(account.avatarSeed)}&shape=circle&size=128`
  return <span aria-hidden className="avatar" data-color={account.color}>
    {image !== 'ready' && initials(account.name)}
    {image !== 'failed' && <img src={src} alt="" loading="lazy" decoding="async" draggable={false}
      crossOrigin="anonymous" referrerPolicy="no-referrer" data-ready={image === 'ready'}
      onLoad={() => setImage('ready')} onError={() => setImage('failed')} />}
  </span>
}

type ListProps = {
  state: Snapshot
  query: string
  searching: boolean
  setQuery: (query: string) => void
  show: (panel: Panel) => void
  send: Send
  reduced: boolean
}

function CardMenu({ menu, close, show, send, move, index, count, filtered, canOpen }: {
  menu: { account: Account; button: HTMLButtonElement }
  close: () => void; show: ListProps['show']; send: Send; move: (by: number) => void
  index: number; count: number; filtered: boolean; canOpen: boolean
}) {
  const { text, direction } = useLocale()
  const ref = useRef<HTMLDivElement>(null)
  const { account, button } = menu
  const [position, setPosition] = useState({ left: 0, top: 0 })
  useLayoutEffect(() => {
    const element = ref.current!
    const scrollHost = button.closest('main')
    const place = () => {
      const rect = button.getBoundingClientRect()
      const viewport = scrollHost?.getBoundingClientRect()
      if (viewport && (rect.bottom < viewport.top || rect.top > viewport.bottom)) {
        close()
        return
      }
      const { width, height } = element.getBoundingClientRect()
      const anchor = direction === 'rtl' ? rect.left : rect.right - width
      const vertical = rect.bottom + height <= window.innerHeight - 10 ? rect.bottom : rect.top - height
      setPosition({
        left: Math.max(10, Math.min(anchor, window.innerWidth - width - 10)),
        top: Math.max(10, Math.min(vertical, window.innerHeight - height - 10)),
      })
    }
    place()
    element.querySelector('button')?.focus({ preventScroll: true })
    const outside = (event: PointerEvent) => {
      if (!element.contains(event.target as Node) && !button.contains(event.target as Node)) close()
    }
    window.addEventListener('pointerdown', outside)
    window.addEventListener('resize', place)
    scrollHost?.addEventListener('scroll', place, { passive: true })
    return () => {
      window.removeEventListener('pointerdown', outside)
      window.removeEventListener('resize', place)
      scrollHost?.removeEventListener('scroll', place)
    }
  }, [button, close, direction])
  function navigate(event: KeyboardEvent) {
    const keys = ['ArrowDown', 'ArrowUp', 'Home', 'End']
    if (event.key === 'Escape' || event.key === 'Tab') {
      if (event.key === 'Escape') {
        event.preventDefault()
        event.stopPropagation()
      }
      close()
      button.focus()
      return
    }
    if (!keys.includes(event.key)) return
    event.preventDefault()
    const items = Array.from(ref.current!.querySelectorAll('button'))
    const index = items.indexOf(document.activeElement as HTMLButtonElement)
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? items.length - 1 :
      (index + (event.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length
    items[next].focus()
  }
  const perform = (action: () => void) => { close(); button.focus(); action() }
  return <div className="popup" ref={ref} style={position} role="menu" aria-label={account.name} onKeyDown={navigate}>
    {canOpen && <button role="menuitem" onClick={() => perform(() => send({ type: 'open', id: account.id }))}><ExternalLink className="directional" />{text.openAccount}</button>}
    <button role="menuitem" onClick={() => perform(() => show({ type: 'rename', account }))}><Pencil />{text.rename}</button>
    <button role="menuitem" onClick={() => perform(() => show({ type: 'edit', account }))}><SlidersHorizontal />{text.edit}</button>
    <button role="menuitem" onClick={() => perform(() => send({ type: 'changeAvatar', id: account.id }))}><Image />{text.changeAvatar}</button>
    {account.status === 'running' && <button role="menuitem" onClick={() => perform(() => send({ type: 'close', id: account.id }))}><XCircle />{text.quitChatGPT}</button>}
    {account.linked && <button role="menuitem" onClick={() => perform(() => send({type: 'unlinkLibrary', id:account.id}))}><XCircle />{text.unlinkLibrary}</button>}
    {!account.linked && account.lastOpened && canOpen && <button role="menuitem" onClick={() => perform(() => show({ type: 'library', account }))}><RefreshCw />{text.library}</button>}
    {account.lastOpened && account.setup !== 'loginRequired' && <button role="menuitem" onClick={() => perform(() => send({ type: 'requireSignIn', id: account.id }))}><RefreshCw />{text.markLogin}</button>}
    {!filtered && index > 0 && <button role="menuitem" onClick={() => perform(() => move(-1))}><ArrowLeft className="directional" />{text.earlier}</button>}
    {!filtered && index < count - 1 && <button role="menuitem" onClick={() => perform(() => move(1))}><ArrowRight className="directional" />{text.later}</button>}
    <hr />
    <button role="menuitem" className="danger" onClick={() => perform(() => show({ type: 'remove', account }))}><Trash2 />{text.remove}</button>
  </div>
}

export function Accounts({ state, query, searching, setQuery, show, send, reduced }: ListProps) {
  const { text, direction, date, accountStatus } = useLocale()
  const filtered = filterAccounts(state.accounts, query)
  const [menu, setMenu] = useState<{ account: Account; button: HTMLButtonElement }>()
  const [drag, setDrag] = useState<string>()
  const [target, setTarget] = useState<string>()
  const grid = useRef<HTMLDivElement>(null)
  const close = useCallback(() => setMenu(undefined), [])
  const duplicates = new Set<string>()
  const names = new Set<string>()
  for (const {name} of state.accounts) {
    if (names.has(name)) duplicates.add(name)
    names.add(name)
  }
  const manualUsage = !!state.refreshingUsage && !state.automaticUsage
  const locked = !!state.progress || manualUsage
  const finishDrag = () => { setDrag(undefined); setTarget(undefined) }
  const move = (id: string, target: string) => {
    const ids = reorder(state.accounts, id, target)
    if (ids) void send({ type: 'reorder', ids })
    finishDrag()
  }
  function showMenu(event: MouseEvent<HTMLButtonElement>, account: Account) {
    const button = event.currentTarget
    setMenu(current => current?.account.id === account.id ? undefined : { button, account })
  }
  function navigate(event: KeyboardEvent<HTMLButtonElement>, index: number) {
    const cols = getComputedStyle(grid.current!).gridTemplateColumns.split(' ').length
    const step = direction === 'rtl' ? -1 : 1
    const offset: Record<string, number> = { ArrowLeft: -step, ArrowRight: step, ArrowUp: -cols, ArrowDown: cols }
    if (!(event.key in offset)) return
    event.preventDefault()
    const next = filtered[index + offset[event.key]]
    if (!next) return
    if (event.altKey && !query && !locked) move(filtered[index].id, next.id)
    else grid.current?.querySelectorAll<HTMLButtonElement>('.open-account')[index + offset[event.key]]?.focus()
  }
  return <>
    <div className="section-bar flex items-center justify-between">
      <h2>{text.accounts}</h2>
      {(state.accounts.length >= 4 || searching || query) && <label className="search flex items-center">
        <Search />
        <input id="search" type="search" placeholder={text.search} aria-label={text.search} value={query}
          onChange={e => setQuery(e.target.value)} onKeyDown={e => { if(e.key === 'Escape') setQuery('') }} />
        {query && <button aria-label={text.clearSearch} onClick={() => setQuery('')}><X /></button>}
      </label>}
    </div>
    <div className="grid-list" ref={grid}>
      <AnimatePresence>
        {filtered.map((account, index) => {
          const selected = state.selected === account.id
          const status = account.status
          const unavailable = !!state.error || (account.status === 'closed' && state.compatibility !== null)
          const label = state.progress?.queued === account.id ? text.queued : accountStatus(account)
          const details = `${text.profile} ${account.id}\n${text.lastOpened} ${date(account.lastOpened)}`
          const name = duplicates.has(account.name) ? `${account.name} · ${account.id.slice(0, 6)}` : account.name
          const animate = !reduced && filtered.length <= 50
          const enter = animate && index < 8
          const SetupIcon = account.setup === 'userConfirmed' ? ShieldCheck : UserRound
          return <article key={account.id} className="account-tile"
            draggable={!query && !locked}
            onDragStart={e => {
              e.dataTransfer.setData('text/plain', account.id)
              e.dataTransfer.effectAllowed = 'move'
              setDrag(account.id)
            }}
            onDragOver={e => { if (drag && drag !== account.id) { e.preventDefault(); setTarget(account.id) } }}
            onDragLeave={e => { if (!(e.relatedTarget instanceof Node) || !e.currentTarget.contains(e.relatedTarget)) setTarget(undefined) }}
            onDrop={e => { e.preventDefault(); if (drag) move(drag, account.id) }}
            onDragEnd={finishDrag}
            onContextMenu={e => { e.preventDefault(); e.currentTarget.querySelector<HTMLButtonElement>('.options')?.click() }}>
            <motion.div layout={animate ? 'position' : false}
              initial={enter ? { opacity: 0, y: 12 } : false}
              animate={{ opacity: drag === account.id ? .42 : 1, y: 0 }}
              exit={animate ? { opacity: 0, y: 5, transition: { duration: .13 } } : undefined}
              transition={{
                default: { duration: animate ? .27 : 0, ease: easeOut },
                y: { duration: animate ? .3 : 0, delay: enter ? Math.min(index, 5) * .024 : 0, ease: easeOut },
                layout: { type: 'spring', stiffness: 430, damping: 38 },
              }}
              className="card" data-palette={account.color} data-selected={selected} data-target={target === account.id}>
              <div className="card-cover">
                {selected && <span className="card-signal" aria-hidden />}
                <button className="open-account" aria-pressed={selected}
                  aria-label={text.accountAction(name, label, text.setup[account.setup])}
                  title={details}
                  disabled={unavailable || manualUsage || state.progress?.phase === 'creating' || (state.progress?.target === account.id && !state.progress.queued)}
                  onKeyDown={e => navigate(e, index)}
                  onClick={() => send({ type: 'open', id: account.id })}>
                  <Avatar account={account} />
                  <span className="identity">
                    <strong><bdi>{name}</bdi></strong>
                    {account.email && <span className="email" title={account.email}><bdi dir="ltr">{account.email}</bdi></span>}
                    <span className="status" data-status={status}>
                      {selected ? <Check aria-label={text.selected} /> : <i aria-hidden />}
                      {label}
                    </span>
                  </span>
                  <span className="card-launch" aria-hidden>
                    {status === 'running' ? text.cardShow : text.cardOpen}
                    <ArrowUpRight className="directional" aria-hidden />
                  </span>
                </button>
                <button className="options tool" type="button" aria-label={text.options(name)} aria-haspopup="menu"
                  aria-expanded={menu?.account.id === account.id} disabled={locked}
                  onClick={event => showMenu(event, account)}><Ellipsis /></button>
              </div>
              <AccountUsage account={account} name={name} refreshing={state.refreshingUsage === account.id}
                automaticEnabled={state.preferences.usageRefreshSeconds > 0}
                failure={state.usageFailures[account.id]}
                disabled={locked || !!state.refreshingUsage || !!state.error || !!state.compatibility || account.status !== 'closed'}
                refresh={() => send({ type: 'refreshUsage', id: account.id })} />
              <div className="card-meta">
                <span className="setup-state" data-setup={account.setup}><SetupIcon aria-hidden />{text.setup[account.setup]}</span>
                {account.lastOpened && <time className="last-opened" dateTime={new Date(account.lastOpened * 1000).toISOString()}
                  title={`${text.lastOpened} ${date(account.lastOpened)}`}><Clock3 aria-hidden />{date(account.lastOpened)}</time>}
              </div>
            </motion.div>
          </article>
        })}
      </AnimatePresence>
      {!query && !state.compatibility && !state.error && <button className="add-card" disabled={locked} onClick={() => show({ type: 'add' })}>
        <span aria-hidden><Plus /></span><strong>{text.addAccount}</strong>
      </button>}
    </div>
    {!filtered.length && query && <div className="empty results">
      <Search /><h2>{text.noMatches}</h2>
      <button className="secondary" onClick={() => setQuery('')}>{text.clearSearch}</button>
    </div>}
    {menu && !locked && <CardMenu menu={menu} close={close} show={show} send={send}
      count={state.accounts.length} index={state.accounts.findIndex(a => a.id === menu.account.id)}
      filtered={!!query} canOpen={menu.account.status === 'running' || !state.compatibility} move={by => {
      const id = menu.account.id
      const current = state.accounts.findIndex(a => a.id === id)
      const next = state.accounts[current + by]
      if (next) move(id, next.id)
    }} />}
  </>
}
