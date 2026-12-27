import { Coins, Gauge, RefreshCw } from 'lucide-react'
import type { CSSProperties } from 'react'
import type { Account, Fault, UsageWindow } from './model'
import { useLocale } from './locale'
import { RevealValue } from './interfaceMotion'

function Quota({ window, fallback }: { window: UsageWindow; fallback: string }) {
  const { text, quota, percent, date } = useLocale()
  const minutes = window.durationMinutes
  const label = !minutes ? fallback : minutes % 1440 === 0 ? quota(minutes / 1440, 'day')
    : minutes % 60 === 0 ? quota(minutes / 60, 'hour') : quota(minutes, 'minute')
  const reset = window.resetsAt ? text.usage.reset(date(window.resetsAt)) : undefined
  const remaining = window.remainingPercent
  const value = percent(remaining)
  return <div className="usage-meter" title={reset} data-low={remaining <= 15}>
    <dt>{label}</dt>
    <dd>
      <span className="meter-value" aria-hidden><strong><RevealValue value={remaining}><bdi>{value}</bdi></RevealValue></strong><span>{text.usage.remaining}</span></span>
      <span className="sr-only">{text.usage.left(value)}</span>
      <span className="meter-track" aria-hidden
        style={{ '--remaining': remaining / 100 } as CSSProperties}><span /></span>
    </dd>
  </div>
}

export function AccountUsage({ account, name, refreshing, automaticEnabled, failure, disabled, refresh }: {
  account: Account
  name: string
  refreshing: boolean
  automaticEnabled: boolean
  failure?: Fault
  disabled: boolean
  refresh: () => void
}) {
  const { text, date, decimal } = useLocale()
  const { usage } = text
  const sample = account.usage
  const credits = sample?.credits
  const balance = credits?.unlimited ? usage.unlimited : credits?.balance != null ? decimal(credits.balance)
    : credits?.hasCredits === false ? usage.noCredits : usage.unavailable
  const running = account.status === 'running'
  const refreshTitle = running ? usage.closeToRefresh : usage.refreshHint
  const emptyMessage = refreshing ? usage.checking : running
    ? automaticEnabled ? usage.afterClose : usage.closedHint
    : usage.unchecked
  return <section className="usage" aria-label={usage.region(name)} aria-busy={refreshing}>
    {sample && <span key={sample.fetchedAt} className="usage-signal" aria-hidden />}
    <div className="usage-heading">
      <h3><Gauge aria-hidden />{usage.heading}</h3>
      <span title={refreshTitle}>
        <button className="usage-refresh" type="button" disabled={disabled} draggable={false}
          aria-label={usage.refreshLabel(name)} onClick={refresh}>
          <RefreshCw className={refreshing ? 'spinner' : ''} aria-hidden />
          {refreshing ? usage.refreshing : usage.refresh}
        </button>
      </span>
    </div>
    <div className="usage-result" aria-live="polite">
      {sample ? <>
        <dl className="usage-metrics">
          {sample.primary && <Quota window={sample.primary} fallback={usage.primary} />}
          {sample.secondary && <Quota window={sample.secondary} fallback={usage.secondary} />}
          <div className="usage-credits">
            <dt><Coins aria-hidden />{usage.credits}</dt>
            <dd className={credits?.hasCredits === false && !credits.unlimited ? 'usage-depleted' : ''}>
              <RevealValue value={balance}>{balance}</RevealValue>
            </dd>
          </div>
        </dl>
        <p className="usage-note">{usage.updated(date(sample.fetchedAt))}</p>
      </> : <div className="usage-empty">
        <Gauge aria-hidden /><p>{emptyMessage}</p>
      </div>}
      {failure && <p className="usage-note usage-depleted">{text.faults[failure]}</p>}
      {sample && running && automaticEnabled && <p className="usage-note">{usage.afterClose}</p>}
    </div>
  </section>
}
