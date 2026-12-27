import { Check, CircleDashed, Plus, Power, Rocket, ShieldCheck, UserRound } from 'lucide-react'
import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { Avatar } from './Accounts'
import { useLocale } from './locale'
import type { Account, Progress } from './model'

const steps = [
  { icon: Plus, key: 'prepare' },
  { icon: Power, key: 'close' },
  { icon: Rocket, key: 'open' },
  { icon: ShieldCheck, key: 'verify' },
] as const

function stage(phase: Progress['phase']) {
  switch (phase) {
    case 'creating': case 'validating': return 0
    case 'closing': case 'waitingForExit': case 'releasing': return 1
    case 'importing': case 'launching': case 'waitingForWindow': return 2
    case 'verifying': return 3
  }
}

type Flight = { operation: Progress; source?: Account; target?: Account; newProfile: boolean }

export function useSwitchActivity(operation: Progress | null, accounts: Account[], selected: string | null, failed: string | null) {
  const previous = useRef<Flight | null>(null)
  const [finished, setFinished] = useState<Flight | null>(null)
  const destination = accounts.find(a => a.id === operation?.target)
  const isNew = operation?.phase === 'creating' || (destination?.lastOpened == null && destination?.setup === 'required')
  const current = operation ? {
    operation,
    source: accounts.find(a => a.id === operation.source) ?? previous.current?.source,
    target: destination,
    newProfile: (isNew || previous.current?.newProfile === true)
      && (!previous.current?.operation.target || previous.current.operation.target === operation.target),
  } : null
  useLayoutEffect(() => {
    if (current) {
      previous.current = current
      setFinished(null)
    } else if (previous.current) {
      const completed = previous.current
      previous.current = null
      if (!failed && selected && selected === completed.operation.target
        && ['waitingForWindow', 'verifying'].includes(completed.operation.phase)) {
        setFinished(completed)
      }
    }
  })
  useEffect(() => {
    if (!finished) return
    const timeout = window.setTimeout(() => setFinished(null), 1700)
    return () => window.clearTimeout(timeout)
  }, [finished])
  return { flight: current ?? (failed || finished?.operation.target !== selected ? null : finished), complete: !operation && !!finished }
}

export function SwitchActivity({ flight, complete, next, cancel }: {
  flight: Flight; complete: boolean; next?: Account; cancel?: () => void
}) {
  const { text } = useLocale()
  const { operation, source, target, newProfile } = flight
  const step = complete ? steps.length : stage(operation.phase)
  return <section className="switch-activity" data-step={step} data-complete={complete} data-new={newProfile}
    aria-label={newProfile ? text.switchMotion.newProfile : text.switchMotion.switchProfile}>
    <div className="switch-activity__beam" aria-hidden />
    <div className="switch-activity__scene" aria-hidden>
      <div className="switch-activity__source">{source ? <Avatar account={source} /> : <UserRound />}</div>
      <div className="switch-activity__route" key={'route-' + (operation.target ?? 'new')}><i /><i /><i /></div>
      <div className="switch-activity__target" key={'avatar-' + (target?.id ?? 'new')}>
        <span className="switch-activity__ring" />
        {target ? <Avatar account={target} /> : <Plus />}
        {complete && <span className="switch-activity__check"><Check /></span>}
      </div>
    </div>
    <div className="switch-activity__copy">
      <small>{newProfile ? text.switchMotion.newProfile : text.switchMotion.switchProfile}</small>
      <div role="status" aria-atomic="true">
        <strong className="switch-activity__phase" key={complete ? 'done' : operation.phase}>
          {complete ? text.switchMotion.done : text.phases[operation.phase]}
        </strong>
        {target && <> · <bdi>{target.name}</bdi></>}
        {next && <span className="switch-activity__next">{text.next} <bdi>{next.name}</bdi></span>}
      </div>
    </div>
    {cancel && <button className="secondary switch-activity__cancel" onClick={cancel}>{text.cancelSwitch}</button>}
    <ol className="switch-activity__steps">
      {steps.map(({icon: Icon, key}, index) => <li key={key} aria-current={index === step ? 'step' : undefined}
        data-state={index < step ? 'done' : index === step ? 'active' : 'pending'}>
        {index < step ? <Check aria-hidden /> : index === step ? <CircleDashed aria-hidden /> : <Icon aria-hidden />}
        <span>{text.switchMotion[key]}</span>
      </li>)}
    </ol>
  </section>
}
