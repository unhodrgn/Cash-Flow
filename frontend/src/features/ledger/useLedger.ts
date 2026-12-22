import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useMe } from '@/features/auth/useMe'
import { api } from '@/lib/api/client'
import { errorFields, errorKey } from '@/lib/api/errors'
import type { components } from '@/lib/api/schema'

// Keyed by user, so the next one on a shared phone never sees the last one's data.
function useLedgerQuery<T>(name: string, get: () => Promise<{ data?: T }>) {
  const { data: me } = useMe()
  return useQuery({
    queryKey: ['ledger', me?.id, name],
    queryFn: async () => {
      const { data } = await get()
      if (!data) throw new Error(`${name} failed`)
      return data
    },
    enabled: !!me,
    retry: false,
    // Offline, fail at once: a paused load would leave a form waiting and let it go on much later.
    networkMode: 'always',
    refetchOnReconnect: true, // 'always' turns it off
  })
}

export const useAccounts = () => useLedgerQuery('accounts', () => api.GET('/api/v1/accounts'))
export const usePeople = () => useLedgerQuery('people', () => api.GET('/api/v1/counterparties'))
export const useCategories = () => useLedgerQuery('categories', () => api.GET('/api/v1/categories'))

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

/** A new idempotency key. `crypto.randomUUID` does not exist on a phone testing over plain http. */
const newKey = () =>
  Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, '0')).join('')

/**
 * Saves a new entry. A failed save keeps its idempotency key, so a retry cannot post twice; a saved entry
 * and `idempotency_key_reused` take a new one. `replayed`: the entry is that of an earlier save with this key.
 */
export function useCreateEntry() {
  const [key, setKey] = useState(newKey)
  const renewKey = () => setKey(newKey())
  async function create(body: Schemas['NewEntryRequest']) {
    const { data, error, response } = await api.POST('/api/v1/entries', { params: { header: { 'Idempotency-Key': key } }, body })
    if (data || error?.error.code === 'idempotency_key_reused') renewKey()
    return { data, error, replayed: response.status === 200 }
  }
  return { create, renewKey }
}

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
  /** Marks an amount that did not parse. */
  const invalid = (field: string) => setError({ error: { code: 'validation', fields: { [field]: 'invalid' } } })
  return { save, invalid, busy, fields, message }
}
