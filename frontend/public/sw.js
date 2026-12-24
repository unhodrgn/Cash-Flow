// `pnpm build` replaces this name with one per build (vite.config.ts).
const CACHE_NAME = 'cashflow-static-v1'

self.addEventListener('install', () => {
  self.skipWaiting()
})

self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) => Promise.all(keys.filter((k) => k !== CACHE_NAME).map((k) => caches.delete(k))))
      .then(() => self.clients.claim()),
  )
})

function isCacheableStaticRequest(request) {
  if (request.method !== 'GET') return false
  const url = new URL(request.url)
  if (url.origin !== self.location.origin) return false
  if (url.pathname.startsWith('/api/')) return false
  return url.pathname.startsWith('/assets/')
}

self.addEventListener('fetch', (event) => {
  if (!isCacheableStaticRequest(event.request)) return
  event.respondWith(
    caches.open(CACHE_NAME).then(async (cache) => {
      const cached = await cache.match(event.request)
      if (cached) return cached
      const response = await fetch(event.request)
      // A server that falls back to index.html answers a missing asset with HTML and status 200.
      const isHtml = response.headers.get('content-type')?.includes('text/html')
      if (response.ok && !isHtml && (response.type === 'basic' || response.type === 'default')) {
        // A full phone must not break the download itself.
        await cache.put(event.request, response.clone()).catch(() => {})
      }
      return response
    }),
  )
})
