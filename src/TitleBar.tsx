import { useEffect, useState } from 'react'
import { Languages, Minus, Moon, Settings2, Square, Sun, X, Copy } from 'lucide-react'
import { desktop } from './bridge'
import { useLocale } from './locale'
import type { Language } from './model'
import image from './assets/profiles.webp'

export function TitleBar({ dark, saving, onTheme, onSettings, nextLanguage, onLanguage }: {
  dark: boolean; saving?: boolean; onTheme?: () => void; onSettings?: () => void
  nextLanguage?: Language; onLanguage?: () => void
}) {
  const { text } = useLocale()
  const [maximized, setMaximized] = useState(false)
  useEffect(() => {
    const check = () => desktop.isMaximized().then(setMaximized)
    void check()
    const stop = desktop.onResized(check)
    return () => { void stop.then(fn => fn()) }
  }, [])
  return <header className="titlebar flex items-center">
    <div className="brand flex flex-1 items-center" data-tauri-drag-region>
      <img src={image} width="32" alt="" draggable={false} />
      <span>{text.title}</span>
    </div>
    {onTheme && <>
      <button className="tool" aria-label={dark ? text.useLight : text.useDark} title={text.toggleTheme}
        disabled={saving} onClick={onTheme}>
        {dark ? <Sun key="sun" className="tool-glyph" /> : <Moon key="moon" className="tool-glyph" />}
      </button>
      {nextLanguage && <button className="tool" aria-label={text.switchLanguage[nextLanguage]}
        title={text.switchLanguage[nextLanguage]} disabled={saving} onClick={onLanguage}><Languages key={nextLanguage} className="tool-glyph" /></button>}
      <button className="tool" aria-label={text.settings} title={text.settings} onClick={onSettings}><Settings2 /></button>
      <span className="divider" />
    </>}
    <button className="caption" aria-label={text.minimize} onClick={() => desktop.minimize()}><Minus /></button>
    <button className="caption" aria-label={maximized ? text.restoreWindow : text.maximize} onClick={() => desktop.toggleMaximize()}>
      {maximized ? <Copy key="restore" className="tool-glyph" /> : <Square key="maximize" className="tool-glyph" />}
    </button>
    <button className="caption exit" aria-label={text.close} onClick={() => desktop.close()}><X /></button>
  </header>
}
