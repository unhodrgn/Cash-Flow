import { useTranslation } from 'react-i18next'
import { useSearchParams } from 'react-router'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { EntryForm } from '@/features/ledger/EntryForm'
import { EntryList } from '@/features/ledger/EntryList'

/** The entry form, filled in from the address. */
export default function NewEntryPage() {
  const { t } = useTranslation()
  const [params] = useSearchParams()
  return (
    <div className="mx-auto flex max-w-sm flex-col gap-4">
      <Card page>
        <CardHeader>
          <h1 className="text-2xl font-bold tracking-tight">{t('entry.title')}</h1>
        </CardHeader>
        <CardContent>
          <EntryForm key={params.toString()} prefill={Object.fromEntries(params)} />
        </CardContent>
      </Card>
      {/* The form tells when it does not load. */}
      <EntryList limit={5} quiet />
    </div>
  )
}
