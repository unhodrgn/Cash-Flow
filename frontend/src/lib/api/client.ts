import createClient from 'openapi-fetch'
import type { paths } from './schema'

export const api = createClient<paths>({
  // Same origin as the page (the plan's baseUrl ""), spelled out because Node's Request rejects relative URLs in tests.
  baseUrl: window.location.origin,
  credentials: 'include',
  headers: { 'X-Requested-With': 'cashflow' },
})
