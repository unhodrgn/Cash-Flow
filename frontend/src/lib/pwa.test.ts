/// <reference types="node" />
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { runInNewContext } from 'node:vm'
import { afterEach, expect, it, vi } from 'vitest'
import { registerServiceWorker } from './pwa'

const frontendDir = resolve(import.meta.dirname, '..', '..')
const publicDir = resolve(frontendDir, 'public')

function readPngSize(path: string) {
  const buf = readFileSync(path)
  const pngMagic = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])
  expect(buf.subarray(0, 8).equals(pngMagic), `${path} is not a PNG`).toBe(true)
  return { width: buf.readUInt32BE(16), height: buf.readUInt32BE(20) }
}

afterEach(() => {
  vi.restoreAllMocks()
})

it('manifest is valid and every icon exists as a PNG with matching dimensions', () => {
  const manifest = JSON.parse(readFileSync(resolve(publicDir, 'manifest.webmanifest'), 'utf8')) as {
    name: string
    short_name: string
    start_url: string
    display: string
    icons: { src: string; sizes: string; type: string; purpose?: string }[]
  }
  expect(manifest.name).toBe('Cash Flow')
  expect(manifest.short_name).toBe('Cash Flow')
  expect(manifest.start_url).toBe('/')
  expect(manifest.display).toBe('standalone')

  expect(manifest.icons.some((i) => i.sizes === '192x192' && i.purpose === 'any')).toBe(true)
  expect(manifest.icons.some((i) => i.sizes === '512x512' && i.purpose === 'any')).toBe(true)
  expect(manifest.icons.some((i) => i.sizes === '512x512' && i.purpose === 'maskable')).toBe(true)

  for (const icon of manifest.icons) {
    expect(icon.type).toBe('image/png')
    const [w, h] = icon.sizes.split('x').map(Number)
    expect(readPngSize(resolve(publicDir, icon.src.replace(/^\//, '')))).toEqual({
      width: w,
      height: h,
    })
  }

  expect(readPngSize(resolve(publicDir, 'icons/apple-touch-icon.png'))).toEqual({
    width: 180,
    height: 180,
  })
})

it('index.html links manifest, apple-touch-icon, viewport-fit=cover, and theme-color', () => {
  const html = readFileSync(resolve(frontendDir, 'index.html'), 'utf8')
  expect(html).toContain('manifest.webmanifest')
  expect(html).toContain('apple-touch-icon.png')
  expect(html).toContain('viewport-fit=cover')
  expect(html).toContain('name="theme-color"')
})

it('registerServiceWorker registers /sw.js only in production when supported', async () => {
  const register = vi.fn().mockResolvedValue({ scope: '/' })
  const prevDescriptor = Object.getOwnPropertyDescriptor(navigator, 'serviceWorker')
  Object.defineProperty(navigator, 'serviceWorker', {
    configurable: true,
    value: { register },
  })
  try {
    expect(await registerServiceWorker(false)).toBeUndefined()
    expect(register).not.toHaveBeenCalled()

    expect(await registerServiceWorker(true)).toEqual({ scope: '/' })
    expect(register).toHaveBeenCalledTimes(1)
    expect(register).toHaveBeenCalledWith('/sw.js')

    register.mockRejectedValueOnce(new Error('blocked'))
    expect(await registerServiceWorker(true)).toBeUndefined()
  } finally {
    if (prevDescriptor) {
      Object.defineProperty(navigator, 'serviceWorker', prevDescriptor)
    } else {
      Reflect.deleteProperty(navigator, 'serviceWorker')
    }
  }
})

it('service worker skips /api/*, non-GET, cross-origin, and navigations, and caches /assets/*', async () => {
  const swSource = readFileSync(resolve(publicDir, 'sw.js'), 'utf8')
  const listeners = new Map<string, (event: unknown) => void>()
  const store = new Map<string, Response>()
  const cache = {
    match: vi.fn(async (req: Request) => store.get(req.url)?.clone()),
    put: vi.fn(async (req: Request, res: Response) => {
      store.set(req.url, res)
    }),
  }
  const caches = {
    open: vi.fn(async () => cache),
    keys: vi.fn(async () => []),
    delete: vi.fn(async () => true),
  }
  const fetchMock = vi.fn(async () => new Response('console.log(1)', { status: 200 }))
  const self = {
    location: { origin: 'https://app.example' },
    addEventListener: (type: string, cb: (event: unknown) => void) => listeners.set(type, cb),
    skipWaiting: vi.fn(),
    clients: { claim: vi.fn() },
  }

  runInNewContext(swSource, { self, caches, fetch: fetchMock, URL, Promise })
  const onFetch = listeners.get('fetch')
  expect(onFetch).toBeTypeOf('function')

  const skippedUrls = [
    new Request('https://app.example/api/v1/me'),
    new Request('https://app.example/api/v1/export/json'),
    new Request('https://app.example/assets/app.js', { method: 'POST' }),
    new Request('https://other.example/assets/app.js'),
    new Request('https://app.example/'),
    new Request('https://app.example/manifest.webmanifest'),
    new Request('https://app.example/icons/icon-192.png'),
  ]
  for (const request of skippedUrls) {
    const respondWith = vi.fn()
    onFetch!({ request, respondWith })
    expect(respondWith, request.url).not.toHaveBeenCalled()
  }

  // First fetch of static asset hits network and caches it; second hits cache only.
  const assetReq = new Request('https://app.example/assets/index-abc.js')
  let firstPromise: Promise<Response> | undefined
  onFetch!({
    request: assetReq,
    respondWith: (p: Promise<Response>) => {
      firstPromise = p
    },
  })
  expect(firstPromise).toBeDefined()
  expect(await (await firstPromise!).text()).toBe('console.log(1)')
  expect(fetchMock).toHaveBeenCalledTimes(1)

  let secondPromise: Promise<Response> | undefined
  onFetch!({
    request: assetReq,
    respondWith: (p: Promise<Response>) => {
      secondPromise = p
    },
  })
  expect(secondPromise).toBeDefined()
  expect(await (await secondPromise!).text()).toBe('console.log(1)')
  expect(fetchMock).toHaveBeenCalledTimes(1)
})
