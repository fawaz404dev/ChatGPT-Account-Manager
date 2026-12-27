import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import tailwind from '@tailwindcss/vite'

export default defineConfig({
  plugins: [react(), tailwind()],
  clearScreen: false,
  server: {
    port: 1420, strictPort: true, host: '127.0.0.1',
    watch: { ignored: ['**/src-tauri/**', '**/test-results/**', '**/release/**', '**/.local/**'] },
  },
  build: { target: 'chrome110', sourcemap: false },
})
