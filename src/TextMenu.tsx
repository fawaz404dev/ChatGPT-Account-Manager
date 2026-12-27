import { ClipboardPaste, Copy, ScanText, Scissors } from 'lucide-react'
import { useLayoutEffect, useRef, useState, type KeyboardEvent, type MouseEvent, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { useLocale } from './locale'

type Anchor = { input: HTMLInputElement; x: number; y: number; selection: boolean }

export function TextMenus({ children }: { children: ReactNode }) {
  const [anchor, setAnchor] = useState<Anchor>()
  function open(event: MouseEvent) {
    if (event.defaultPrevented) return
    event.preventDefault()
    const input = event.target
    if (!(input instanceof HTMLInputElement) || input.disabled || input.readOnly) return
    const rect = input.getBoundingClientRect()
    const x = event.clientX || (getComputedStyle(input).direction === 'rtl' ? rect.right : rect.left)
    const y = event.clientY || rect.bottom
    const selection = input.selectionStart !== input.selectionEnd || !!document.getSelection()?.toString()
    setAnchor({ input, x, y, selection })
  }
  return <div className="contents" onContextMenu={open}>
    {children}
    {anchor && createPortal(
      <TextMenu key={`${anchor.x}:${anchor.y}`} anchor={anchor} close={() => setAnchor(undefined)} />,
      anchor.input.closest('dialog') ?? document.body,
    )}
  </div>
}

function TextMenu({ anchor, close }: { anchor: Anchor; close: () => void }) {
  const { text, direction } = useLocale()
  const ref = useRef<HTMLDivElement>(null)
  const [position, setPosition] = useState({ left: 0, top: 0 })
  const [pasteFailed, setPasteFailed] = useState(false)
  const { input, x, y, selection } = anchor

  useLayoutEffect(() => {
    const menu = ref.current!
    const { width, height } = menu.getBoundingClientRect()
    setPosition({
      left: Math.max(10, Math.min(direction === 'rtl' ? x - width : x, window.innerWidth - width - 10)),
      top: Math.max(10, Math.min(y, window.innerHeight - height - 10)),
    })
    menu.querySelector<HTMLButtonElement>('button:enabled')?.focus()
    const outside = (event: PointerEvent) => {
      if (!menu.contains(event.target as Node)) close()
    }
    window.addEventListener('pointerdown', outside)
    window.addEventListener('resize', close)
    return () => {
      window.removeEventListener('pointerdown', outside)
      window.removeEventListener('resize', close)
    }
  }, [anchor, direction])

  function keys(event: KeyboardEvent) {
    if (event.key === 'Escape' || event.key === 'Tab') {
      event.preventDefault()
      event.stopPropagation()
      close()
      input.focus()
      return
    }
    if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return
    event.preventDefault()
    const buttons = Array.from(ref.current!.querySelectorAll<HTMLButtonElement>('button:enabled'))
    const index = buttons.indexOf(document.activeElement as HTMLButtonElement)
    const step = event.key === 'ArrowDown' ? 1 : -1
    buttons[(index + step + buttons.length) % buttons.length]?.focus()
  }

  function command(action: 'cut' | 'copy' | 'selectAll') {
    close()
    input.focus()
    document.execCommand(action)
  }

  async function paste() {
    try {
      const content = await navigator.clipboard.readText()
      if (input.isConnected) {
        input.focus()
        document.execCommand('insertText', false, content)
      }
      close()
    } catch {
      setPasteFailed(true)
    }
  }

  return <div className="popup text-menu" style={position} role="menu" ref={ref}
    aria-label={text.editing.menu} onKeyDown={keys} onContextMenu={event => event.preventDefault()}>
    <button type="button" role="menuitem" disabled={!selection} onClick={() => command('cut')}><Scissors />{text.editing.cut}</button>
    <button type="button" role="menuitem" disabled={!selection} onClick={() => command('copy')}><Copy />{text.editing.copy}</button>
    <button type="button" role="menuitem" onClick={paste}><ClipboardPaste />{text.editing.paste}</button>
    <button type="button" role="menuitem" disabled={!input.value} onClick={() => command('selectAll')}><ScanText />{text.editing.selectAll}</button>
    {pasteFailed && <p role="alert">{text.editing.pasteUnavailable}</p>}
  </div>
}
