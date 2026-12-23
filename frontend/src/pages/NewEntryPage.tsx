import { useTranslation } from 'react-i18next'
import { useSearchParams } from 'react-router'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { NewEntryForm } from '@/features/ledger/EntryForm'

/** The entry form, filled in from the address. */
export default function NewEntryPage() {
  const { t } = useTranslation()
  const [params] = useSearchParams()
  return (
    <Card className="mx-auto w-full max-w-sm">
      <CardHeader>
        <h1 className="text-lg font-medium">{t('entry.title')}</h1>
      </CardHeader>
      <CardContent>
        <NewEntryForm key={params.toString()} prefill={Object.fromEntries(params)} />
      </CardContent>
    </Card>
  )
}
