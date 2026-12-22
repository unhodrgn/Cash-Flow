import createClient from 'openapi-fetch'
import type { paths } from './schema'

export const api = createClient<paths>({
  // Same origin as the page (the plan's baseUrl ""), spelled out because Node's Request rejects relative URLs in tests.
  baseUrl: window.location.origin,
  credentials: 'include',
  headers: { 'X-Requested-With': 'cashflow' },
})

let unauthenticated: (() => void) | undefined

/** Registers what to do when a request finds no session (401); returns the unregister function. */
export function onUnauthenticated(cb: () => void) {
  unauthenticated = cb
  return () => {
    if (unauthenticated === cb) unauthenticated = undefined
  }
}

api.use({
  onResponse({ request, response, schemaPath }) {
    // A wrong password is a 401 too (`invalid_credentials`), not a lost session.
    const login = request.method === 'POST' && schemaPath === '/api/v1/auth/login'
    if (response.status === 401 && !login) unauthenticated?.()
  },
})
