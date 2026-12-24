// @vitest-environment node
/// <reference types="node" />
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { runInNewContext } from 'node:vm'
import { expect, it, vi } from 'vitest'
import { stampServiceWorker } from '../../vite.config'

const source = readFileSync(resolve(import.meta.dirname, '../../public/sw.js'), 'utf8')
const appJs = 'https://app.example/assets/index-abc.js'

/** The phone's cache storage: it outlives every version of the worker. */
function cacheStorage() {
  const stores = new Map<string, Map<string, Response>>()
  return {
    stores,
    keys: async () => [...stores.keys()],
    delete: async (name: string) => stores.delete(name),
    open: async (name: string) => {
      const store = stores.get(name) ?? new Map<string, Response>()
      stores.set(name, store)
      return {
        match: async (req: Request) => store.get(req.url)?.clone(),
        put: async (req: Request, res: Response) => void store.set(req.url, res),
      }
    },
  }
}

function startWorker(swSource: string, caches: ReturnType<typeof cacheStorage>, fetch: () => Promise<Response>) {
  const listeners = new Map<string, (event: unknown) => void>()
  const self = {
    location: { origin: 'https://app.example' },
    addEventListener: (type: string, cb: (event: unknown) => void) => listeners.set(type, cb),
    skipWaiting: vi.fn(),
    clients: { claim: vi.fn() },
  }
  runInNewContext(swSource, { self, caches, fetch, URL, Promise })
  return {
    activate: () => new Promise((done) => listeners.get('activate')!({ waitUntil: done })),
    get: (url: string) =>
      new Promise<Response>((done) =>
        listeners.get('fetch')!({ request: new Request(url), respondWith: done }),
      ),
  }
}

const script = async () =>
  new Response('console.log(1)', { headers: { 'content-type': 'text/javascript' } })

it('the cache name depends only on the asset names of the build', () => {
  const build = stampServiceWorker(source, ['assets/a-1.js', 'assets/b-1.css'])
  expect(build).toMatch(/^const CACHE_NAME = 'cashflow-static-[0-9a-f]{16}'$/m)
  expect(stampServiceWorker(source, ['assets/b-1.css', 'assets/a-1.js'])).toBe(build)
  expect(stampServiceWorker(source, ['assets/a-2.js', 'assets/b-1.css'])).not.toBe(build)
  expect(() => stampServiceWorker('// no cache name', [])).toThrow()
})

it('a new build deletes the assets of old builds and passes requests for them to the network', async () => {
  const caches = cacheStorage()
  await startWorker(source, caches, script).get(appJs)
  await startWorker(stampServiceWorker(source, ['assets/a-1.js']), caches, script).get(appJs)
  expect(caches.stores.size).toBe(2)

  const notFound = vi.fn(async () => new Response('', { status: 404 }))
  const worker = startWorker(stampServiceWorker(source, ['assets/a-2.js']), caches, notFound)
  await worker.activate()
  expect(caches.stores.size).toBe(0)

  expect((await worker.get(appJs)).status).toBe(404)
  expect((await worker.get(appJs)).status).toBe(404)
  expect(notFound).toHaveBeenCalledTimes(2)
})

it('an HTML answer for an asset is passed on but never cached', async () => {
  const html = vi.fn(
    async () => new Response('<!doctype html>', { headers: { 'content-type': 'text/html; charset=utf-8' } }),
  )
  const worker = startWorker(source, cacheStorage(), html)
  expect(await (await worker.get(appJs)).text()).toBe('<!doctype html>')
  await worker.get(appJs)
  expect(html).toHaveBeenCalledTimes(2)
})

it('an asset still loads when the phone has no room to cache it', async () => {
  const caches = cacheStorage()
  const open = caches.open
  caches.open = async (name) => ({
    ...(await open(name)),
    put: async () => {
      throw new Error('QuotaExceededError')
    },
  })
  expect(await (await startWorker(source, caches, script).get(appJs)).text()).toBe('console.log(1)')
})
