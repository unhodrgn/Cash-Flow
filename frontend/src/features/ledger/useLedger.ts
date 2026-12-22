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

/** Changes an account. The answer goes into the cached list, so it shows even if the reload after it fails. */
export function usePatchAccount(id: string) {
  const queryClient = useQueryClient()
  const { data: me } = useMe()
  return async (body: components['schemas']['UpdateAccount']) => {
    const result = await api.PATCH('/api/v1/accounts/{id}', { params: { path: { id } }, body })
    const { data } = result
    if (data) {
      queryClient.setQueryData<components['schemas']['AccountView'][]>(['ledger', me?.id, 'accounts'], (list) =>
        list?.map((a) => (a.id === id ? data : a)),
      )
    }
    return result
  }
}

/** A new idempotency key. `crypto.randomUUID` does not exist on a phone testing over plain http. */
export const newKey = () =>
  Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, '0')).join('')

/**
 * The state of a form that writes to the ledger. `inputs` are the API fields it has an input for;
 * the error of any other field is told in `message`.
 */
export function useLedgerForm(inputs: string[]) {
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
  const message = error === undefined ? undefined : reasons.join('. ') || t(errorKey(error))
  /** Marks an amount that did not parse. */
  const invalid = (field: string) => setError({ error: { code: 'validation', fields: { [field]: 'invalid' } } })
  return { save, invalid, busy, fields, message }
}
