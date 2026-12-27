import { invoke } from '@tauri-apps/api/core'
import { ArrowUpRight, CalendarDays, Globe2, Mail, MapPin, MessageCircle } from 'lucide-react'
import { useState } from 'react'
import { useLocale } from './locale'
import lightLogo from './assets/takwed/logo-light.png'
import darkLogo from './assets/takwed/logo-dark.png'

const contacts = [
  { link: 'website', href: 'https://takwed.net/', value: 'takwed.net', Icon: Globe2 },
  { link: 'email', href: 'mailto:info@takwed.net', value: 'info@takwed.net', Icon: Mail },
  { link: 'whatsApp', href: 'https://wa.me/201111933193', value: '+201111933193', Icon: MessageCircle },
] as const

export function TakwedMark() {
  return <span className="takwed-mark" aria-hidden>
    <img src={lightLogo} alt="" width={2754} height={1154} data-logo-mode="light" draggable={false} />
    <img src={darkLogo} alt="" width={2754} height={1154} data-logo-mode="dark" draggable={false} />
  </span>
}

export function DeveloperSection() {
  const { text, decimal } = useLocale()
  const copy = text.developer
  const [linkFailed, setLinkFailed] = useState(false)

  async function open(link: (typeof contacts)[number]['link']) {
    setLinkFailed(false)
    try {
      const opened = await invoke<boolean>('open_developer_link', { link })
      setLinkFailed(!opened)
    } catch {
      setLinkFailed(true)
    }
  }

  return <section className="developer-section" aria-labelledby="developer-company">
    <div className="developer-hero">
      <div className="developer-intro">
        <span className="developer-role">{copy.role}</span>
        <h3 id="developer-company">{copy.company}</h3>
        <span className="developer-tagline">{copy.tagline}</span>
      </div>
      <div className="developer-signature"><TakwedMark /></div>
    </div>
    <div className="developer-rights">
      <span>© <bdi>{decimal('2026')}</bdi> {copy.company}</span>
      <span>{copy.rights}</span>
    </div>
    <p className="developer-description">{copy.description}</p>
    <dl className="developer-facts">
      <div>
        <dt><MapPin aria-hidden />{copy.headquarters}</dt>
        <dd>{copy.address}</dd>
      </div>
      <div>
        <dt><CalendarDays aria-hidden />{copy.founded}</dt>
        <dd><bdi>{decimal('2018')}</bdi></dd>
      </div>
    </dl>
    <nav className="developer-contacts" aria-label={copy.contact}>
      {contacts.map(({ link, href, value, Icon }) => <a key={link} href={href}
        onClick={event => { event.preventDefault(); void open(link) }}>
        <span className="developer-contact-icon"><Icon aria-hidden /></span>
        <span className="developer-contact-label">
          <strong>{copy[link]}</strong>
          <bdi dir="ltr">{value}</bdi>
        </span>
        <ArrowUpRight className="directional" aria-hidden />
      </a>)}
    </nav>
    {linkFailed && <p className="danger" role="alert">{copy.openError}</p>}
  </section>
}
