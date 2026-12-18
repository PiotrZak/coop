import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'

// Static site → GCS bucket (https://storage.googleapis.com/coop-agentic-web/)
export default defineConfig({
  plugins: [react()],
  base: './',
})
