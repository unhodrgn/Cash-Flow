/// <reference types="vitest/config" />
import tailwindcss from '@tailwindcss/vite'
import react from '@vitejs/plugin-react'
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { defineConfig, type Plugin } from 'vite'

// A new cache name per build makes the worker's `activate` delete the assets of old builds.
// Asset names carry a content hash, so an unchanged rebuild keeps its cache.
export function stampServiceWorker(source: string, fileNames: string[]): string {
  const id = createHash('sha256').update(fileNames.toSorted().join('\n')).digest('hex').slice(0, 16)
  const stamped = source.replace("'cashflow-static-v1'", `'cashflow-static-${id}'`)
  if (stamped === source) throw new Error('CACHE_NAME not found in public/sw.js')
  return stamped
}

function serviceWorkerCacheName(): Plugin {
  return {
    name: 'service-worker-cache-name',
    apply: 'build',
    generateBundle: {
      order: 'post',
      handler(_options, bundle) {
        const source = readFileSync(new URL('./public/sw.js', import.meta.url), 'utf8')
        // Written after Vite has copied public/, so it replaces the plain copy in dist/.
        this.emitFile({
          type: 'asset',
          fileName: 'sw.js',
          source: stampServiceWorker(source, Object.keys(bundle)),
        })
      },
    },
  }
}

// https://vite.dev/config/
export default defineConfig({
  plugins: [react(), tailwindcss(), serviceWorkerCacheName()],
  resolve: {
    alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) },
  },
  server: {
    proxy: { '/api': process.env.API_ORIGIN ?? 'http://127.0.0.1:8080' },
  },
  test: {
    environment: 'jsdom',
    setupFiles: 'src/test/i18n.ts',
    include: ['src/**/*.{test,spec}.{ts,tsx}'],
  },
})
