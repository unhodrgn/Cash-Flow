import { useInfiniteQuery, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useMe } from '@/features/auth/useMe'
import { api } from '@/lib/api/client'
import { errorFields, errorKey } from '@/lib/api/errors'
import type { components } from '@/lib/api/schema'

export const loading = {
  retry: false,
  // Offline, fail at once: a paused load would leave a form waiting and let it go on much later.
  networkMode: 'always',
  refetchOnReconnect: true, // 'always' turns it off
} as const

export async function loaded<T>(name: string, answer: Promise<{ data?: T }>): Promise<T> {
  const { data } = await answer
  if (!data) throw new Error(`${name} failed`)
  return data
}

// Keyed by user, so the next one on a shared phone never sees the last one's data.
export function useLedgerQuery<T>(name: string, get: () => Promise<{ data?: T }>) {
  const { data: me } = useMe()
  return useQuery({ queryKey: ['ledger', me?.id, name], queryFn: () => loaded(name, get()), enabled: !!me, ...loading })
}

export const useAccounts = () => useLedgerQuery('accounts', () => api.GET('/api/v1/accounts'))
export const usePeople = () => useLedgerQuery('people', () => api.GET('/api/v1/counterparties'))
export const useCategories = () => useLedgerQuery('categories', () => api.GET('/api/v1/categories'))

export type EntryFilter = {
  status?: 'to_confirm'
  account_id?: string
  counterparty_id?: string
  refund_of?: string
  from?: string
  to?: string
  currency?: string
  category?: string
  cash_row?: Schemas['CashRow']
  q?: string
}

/** Entries, newest first, in pages of 50. */
export function useEntries(filter: EntryFilter = {}) {
  const { data: me } = useMe()
  return useInfiniteQuery({
    queryKey: ['ledger', me?.id, 'entries', filter],
    queryFn: ({ pageParam: cursor }) => loaded('entries', api.GET('/api/v1/entries', { params: { query: { ...filter, cursor } } })),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (page) => page.next ?? undefined,
    enabled: !!me,
    ...loading,
  })
}

export const useToConfirm = () => useLedgerQuery('to-confirm', () => api.GET('/api/v1/entries/to-confirm'))

/** One entry, `null` if there is none with this id; none is loaded without an id. */
export function useEntry(id?: string) {
  const { data: me } = useMe()
  return useQuery({
    queryKey: ['ledger', me?.id, 'entry', id],
    queryFn: async () => {
      const answer = await api.GET('/api/v1/entries/{id}', { params: { path: { id: id! } } })
      return answer.response.status === 404 ? null : loaded('entry', Promise.resolve(answer))
    },
    enabled: !!me && !!id,
    ...loading,
  })
}

/** Reloads the ledger data on the screen; every ledger write awaits it. */
export function useRefreshLedger(): () => Promise<void> {
  const queryClient = useQueryClient()
  const { data: me } = useMe()
  return () => queryClient.invalidateQueries({ queryKey: ['ledger', me?.id] })
}

type Schemas = components['schemas']

/** Changes the name or `archived` of an account, a person or a category. */
export type Patch = (body: { name?: string; archived?: boolean }) => Promise<{ data?: unknown; error?: unknown; response?: Response }>

/** A change of one row. The answer goes into the cached list, so it shows even if the reload after it fails. */
function usePatch<T, B>(list: string, id: keyof T, patch: (body: B) => Promise<{ data?: T; error?: unknown }>) {
  const queryClient = useQueryClient()
  const { data: me } = useMe()
  return async (body: B) => {
    const result = await patch(body)
    const { data } = result
    if (data) {
      queryClient.setQueryData<T[]>(['ledger', me?.id, list], (rows) => rows?.map((row) => (row[id] === data[id] ? data : row)))
    }
    return result
  }
}

export const usePatchAccount = (id: string) =>
  usePatch('accounts', 'id', (body: Schemas['UpdateAccount']) => api.PATCH('/api/v1/accounts/{id}', { params: { path: { id } }, body }))
export const usePatchPerson = (id: string) =>
  usePatch('people', 'id', (body: Schemas['UpdateCounterparty']) => api.PATCH('/api/v1/counterparties/{id}', { params: { path: { id } }, body }))
export const usePatchCategory = (key: string) =>
  usePatch('categories', 'key', (body: Schemas['UpdateCategory']) => api.PATCH('/api/v1/categories/{key}', { params: { path: { key } }, body }))

/** Adds a person. The answer goes into the cached list, so they can be chosen even if the reload after it fails. */
export function useCreatePerson() {
  const queryClient = useQueryClient()
  const { data: me } = useMe()
  return async (body: Schemas['CreateCounterparty']) => {
    const result = await api.POST('/api/v1/counterparties', { body })
    const { data } = result
    if (data) queryClient.setQueryData<Schemas['Counterparty'][]>(['ledger', me?.id, 'people'], (people) => people && [...people, data])
    return result
  }
}

export const parseReceiptImage = (image_base64: string) =>
  api.POST('/api/v1/entries/parse-receipt', { body: { image_base64 } })

/** A new idempotency key. `crypto.randomUUID` does not exist on a phone testing over plain http. */
export const newKey = () =>
  Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, '0')).join('')

/**
 * Saves a new entry. A failed save keeps its idempotency key, so a retry cannot post twice; a saved entry
 * and `idempotency_key_reused` take a new one. `kept` is the key of a draft that comes back. `replayed`: the entry is that of an earlier save with this key.
 */
export function useCreateEntry(kept?: string) {
  const [key, setKey] = useState(() => kept ?? newKey())
  const renewKey = () => setKey(newKey())
  async function create(body: Schemas['NewEntryRequest']) {
    const { data, error, response } = await api.POST('/api/v1/entries', { params: { header: { 'Idempotency-Key': key } }, body })
    if (data || error?.error.code === 'idempotency_key_reused') renewKey()
    return { data, error, replayed: response.status === 200 }
  }
  return { create, key, renewKey }
}

/** A change of one entry. The answer goes into the cache, so it shows even if the reload after it fails. */
function useEntryChange<A extends unknown[]>(id: string, change: (...args: A) => Promise<{ data?: Schemas['EntryView']; error?: unknown }>) {
  const queryClient = useQueryClient()
  const { data: me } = useMe()
  return async (...args: A) => {
    const result = await change(...args)
    if (result.data) queryClient.setQueryData(['ledger', me?.id, 'entry', id], result.data)
    return result
  }
}

export const useUpdateEntry = (id: string) =>
  useEntryChange(id, (body: Schemas['NewEntryRequest']) => api.PUT('/api/v1/entries/{id}', { params: { path: { id } }, body }))
/** Deletes an entry for the user; it stays in the database as `void`. */
export const useVoidEntry = (id: string) => useEntryChange(id, () => api.POST('/api/v1/entries/{id}/void', { params: { path: { id } } }))

/**
 * The state of a form that writes to the ledger. `inputs` are the API fields it has an input for;
 * the error of any other field is told in `message`. `context` picks an error text of its own, if there is one.
 */
export function useLedgerForm(inputs: string[], context?: string) {
  const { t } = useTranslation()
  const refresh = useRefreshLedger()
  const [error, setError] = useState<unknown>()
  const [busy, setBusy] = useState(false)

  /** Runs the write, then reloads the ledger, also after a failure: the write may have arrived. Returns its data, or undefined if it failed. */
  async function save<T>(write: () => Promise<{ data?: T; error?: unknown }>): Promise<T | undefined> {
    setBusy(true)
    setError(undefined)
    try {
      const { data, error } = await write()
      if (!data) setError(error ?? {})
      return data
    } catch {
      setError({})
    } finally {
      await refresh()
      setBusy(false)
    }
  }

  const fields = errorFields(error)
  const others = Object.keys(fields).filter((f) => !inputs.includes(f))
  const reasons = others.map((f) => t(`fieldErrors.${fields[f]}`, { defaultValue: t('fieldErrors.invalid') }))
  const message = error === undefined ? undefined : reasons.join('. ') || t(errorKey(error), { context })
  /** Marks fields, each with its `fieldErrors.*` reason. */
  const reject = (fields: Record<string, string>) => setError({ error: { code: 'validation', fields } })
  /** Marks an amount that did not parse. */
  const invalid = (field: string) => reject({ [field]: 'invalid' })
  const clear = () => setError(undefined)
  /** Takes back the errors that a change has settled; the message goes with the last one. */
  function settle(isSettled: (field: string, reason: string) => boolean) {
    setError((now: unknown) => {
      const all = Object.entries(errorFields(now))
      const left = all.filter(([field, reason]) => !isSettled(field, reason))
      if (left.length === all.length) return now
      return left.length > 0 ? { error: { code: 'validation', fields: Object.fromEntries(left) } } : undefined
    })
  }
  return { save, reject, invalid, clear, settle, busy, fields, message }
}
