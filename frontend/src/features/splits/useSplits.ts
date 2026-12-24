import { useQuery } from '@tanstack/react-query'
import { useMe } from '@/features/auth/useMe'
import { loaded, loading } from '@/features/ledger/useLedger'
import { api } from '@/lib/api/client'
import type { components } from '@/lib/api/schema'

type Schemas = components['schemas']

/** Incoming and outgoing split proposals, keyed under `ledger` so writes refresh badges. */
export function useSplits() {
  const { data: me } = useMe()
  return useQuery({
    queryKey: ['ledger', me?.id, 'splits'],
    queryFn: () => loaded('splits', api.GET('/api/v1/splits')),
    enabled: !!me,
    refetchInterval: 60_000,
    refetchOnWindowFocus: true,
    ...loading,
  })
}

export const createCounterpartyLinkInvite = (id: string) =>
  api.POST('/api/v1/counterparties/{id}/link-invite', { params: { path: { id } } })

export const previewCounterpartyLinkInvite = (code: string) =>
  api.GET('/api/v1/counterparties/link-invites/{code}', { params: { path: { code } } })

export const acceptCounterpartyLinkInvite = (code: string, body: Schemas['AcceptLinkInviteRequest']) =>
  api.POST('/api/v1/counterparties/link-invites/{code}/accept', { params: { path: { code } }, body })

export const deleteCounterpartyLink = (id: string) =>
  api.DELETE('/api/v1/counterparties/{id}/link', { params: { path: { id } } })

export const acceptSplit = (id: string, body: Schemas['AcceptSplitRequest']) =>
  api.POST('/api/v1/splits/{id}/accept', { params: { path: { id } }, body })

export const declineSplit = (id: string) =>
  api.POST('/api/v1/splits/{id}/decline', { params: { path: { id } } })

export const applyVoidSplit = (id: string) =>
  api.POST('/api/v1/splits/{id}/apply-void', { params: { path: { id } } })
