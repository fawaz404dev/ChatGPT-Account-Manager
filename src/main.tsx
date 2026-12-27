import { createRoot } from 'react-dom/client'
import './styles.css'
import { App } from './App'
import { TrayMenu } from './TrayMenu'
import { desktop } from './bridge'

createRoot(document.getElementById('root')!).render(desktop.label === 'tray-menu' ? <TrayMenu /> : <App />)
