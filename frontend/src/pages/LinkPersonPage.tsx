import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate, useSearchParams } from 'react-router'
import { BackLink } from '@/components/ui/back-link'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { Field } from '@/features/auth/Field'
import { SelectField } from '@/features/auth/SelectField'
import { formatDate } from '@/features/ledger/date'
import { Notes } from '@/features/ledger/Notes'
import { usePeople, useRefreshLedger } from '@/features/ledger/useLedger'
import {
  acceptCounterpartyLinkInvite,
  previewCounterpartyLinkInvite,
} from '@/features/splits/useSplits'
import { errorFields, errorKey } from '@/lib/api/errors'

export default function LinkPersonPage() {
  const { t, i18n } = useTranslation()
  const [params] = useSearchParams()
  const navigate = useNavigate()
  const refresh = useRefreshLedger()
  const { data: people } = usePeople()

  const initialCode = params.get('code')?.trim() ?? ''
  const [code, setCode] = useState(initialCode)
  const [submittedCode, setSubmittedCode] = useState(initialCode)
  const [selectedId, setSelectedId] = useState('')
  const [newName, setNewName] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string>()
  const [fields, setFields] = useState<Record<string, string>>({})

  const previewQuery = useQuery({
    queryKey: ['link-invite', submittedCode],
    queryFn: async () => {
      const { data, error: err } = await previewCounterpartyLinkInvite(submittedCode)
      if (!data) throw new Error(errorKey(err))
      return data
    },
    enabled: !!submittedCode,
    retry: false,
  })

  const preview = previewQuery.data
  const previewError = previewQuery.error instanceof Error ? t(previewQuery.error.message) : undefined
  const effectiveNewName = newName ?? preview?.sender_display_name ?? ''
  const candidates = (people ?? []).filter((p) => !p.archived && !p.linked_display_name)

  async function confirm(e: React.SyntheticEvent) {
    e.preventDefault()
    const trimmed = submittedCode.trim()
    if (!trimmed || !preview) return
    setBusy(true)
    setError(undefined)
    setFields({})
    try {
      const body = selectedId
        ? { counterparty_id: selectedId }
        : { new_name: effectiveNewName.trim() }
      const { data, error: err } = await acceptCounterpartyLinkInvite(trimmed, body)
      if (!data) {
        setFields(errorFields(err))
        setError(t(errorKey(err)))
        return
      }
      await refresh()
      void navigate(`/people/${data.id}`, { replace: true })
    } catch {
      setError(t('errors.unknown'))
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="mx-auto flex w-full max-w-sm flex-col gap-2">
      <BackLink to="/people" />
      <Card page className="w-full">
        <CardHeader>
          <h1 className="text-2xl font-bold tracking-tight">{t('splits.linkPageTitle')}</h1>
        </CardHeader>
      <CardContent className="flex flex-col gap-4">
        <form
          onSubmit={(e) => {
            e.preventDefault()
            setError(undefined)
            setNewName(null)
            setSubmittedCode(code.trim())
          }}
          className="flex flex-col gap-3"
        >
          <Field
            label={t('splits.linkCodeLabel')}
            autoComplete="off"
            value={code}
            onChange={(e) => setCode(e.target.value)}
          />
          <Button type="submit" variant="secondary" disabled={busy || previewQuery.isFetching || !code.trim()}>
            {t('splits.linkCheck')}
          </Button>
        </form>

        {preview && (
          <form onSubmit={(e) => void confirm(e)} className="flex flex-col gap-4 border-t pt-4">
            <div className="flex flex-col gap-1">
              <p className="text-sm font-medium">
                {t('splits.linkPrompt', { name: preview.sender_display_name })}
              </p>
              <p className="text-xs text-muted-foreground">
                {t('people.linkExpires', {
                  date: formatDate(preview.expires_at.slice(0, 10), i18n.language),
                })}
              </p>
            </div>

            {candidates.length > 0 && (
              <SelectField
                label={t('splits.linkExisting')}
                value={selectedId}
                onChange={(e) => setSelectedId(e.target.value)}
                error={fields.counterparty_id}
                options={[
                  { value: '', label: t('splits.linkCreateNew') },
                  ...candidates.map((p) => ({ value: p.id, label: p.name })),
                ]}
              />
            )}

            {!selectedId && (
              <Field
                label={t('splits.linkNewName')}
                autoComplete="off"
                required
                maxLength={50}
                value={effectiveNewName}
                onChange={(e) => setNewName(e.target.value)}
                error={fields.new_name}
              />
            )}

            <Button type="submit" size="lg" disabled={busy || (!selectedId && !effectiveNewName.trim())}>
              {t('splits.linkConfirm')}
            </Button>
          </form>
        )}

        <Notes message={error ?? previewError} />
      </CardContent>
      </Card>
    </div>
  )
}
