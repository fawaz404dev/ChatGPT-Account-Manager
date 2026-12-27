import { MotionConfig } from 'motion/react'
import { createContext, useContext, useLayoutEffect, useState, type ReactNode } from 'react'

const preference = '(prefers-reduced-motion: reduce)'
const QuietMotion = createContext(false)
export const easeOut = [.22, 1, .36, 1] as const

export function InterfaceMotion({ reduce, children }: { reduce?: boolean; children: ReactNode }) {
  const [systemReduced, setSystemReduced] = useState(() => matchMedia(preference).matches)
  const quiet = !!reduce || systemReduced

  useLayoutEffect(() => {
    const query = matchMedia(preference)
    const change = () => setSystemReduced(query.matches)
    change()
    query.addEventListener('change', change)
    return () => query.removeEventListener('change', change)
  }, [])

  useLayoutEffect(() => {
    document.documentElement.dataset.motion = quiet ? 'reduced' : 'normal'
  }, [quiet])

  return <QuietMotion.Provider value={quiet}>
    <MotionConfig reducedMotion={quiet ? 'always' : 'never'} transition={{ ease: easeOut, duration: quiet ? 0 : .21 }}>
      {children}
    </MotionConfig>
  </QuietMotion.Provider>
}

export function useQuietMotion() {
  return useContext(QuietMotion)
}

export function RevealValue({ value, children }: { value: string | number; children: ReactNode }) {
  return <span key={value} className="value-reveal">{children}</span>
}
