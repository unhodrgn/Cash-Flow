import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Button } from '@/components/ui/button'
import { api } from '@/lib/api/client'
import { errorKey } from '@/lib/api/errors'

function filenameFrom(header: string | null, fallback: string) {
  const match = header?.match(/filename="([^"]+)"/)
  return match?.[1] ?? fallback
}

function triggerDownload(blob: Blob, filename: string) {
  const url = URL.createObjectURL(blob)
  try {
    const link = document.createElement('a')
    link.href = url
    link.download = filename
    document.body.appendChild(link)
    link.click()
    link.remove()
  } finally {
    URL.revokeObjectURL(url)
  }
}

export function ExportSection() {
  const { t } = useTranslation()
  const [busy, setBusy] = useState<'json' | 'csv'>()
  const [error, setError] = useState<string>()

  async function download(kind: 'json' | 'csv') {
    setBusy(kind)
    setError(undefined)
    try {
      const path = kind === 'json' ? '/api/v1/export/json' : '/api/v1/export/csv'
      const fallback = kind === 'json' ? 'cashflow-export.json' : 'cashflow-entries.csv'
      const { data, error, response } = await api.GET(path, { parseAs: 'blob' })
      if (!response.ok || !(data instanceof Blob)) {
        setError(error ? errorKey(error) : 'errors.unknown')
        return
      }
      triggerDownload(data, filenameFrom(response.headers.get('content-disposition'), fallback))
    } catch {
      setError('errors.unknown')
    } finally {
      setBusy(undefined)
    }
  }

  return (
    <section className="flex flex-col gap-3 border-t pt-6">
      <h2 className="font-medium">{t('settings.dataTitle')}</h2>
      <div className="flex flex-col gap-2">
        <Button type="button" variant="outline" disabled={busy !== undefined} onClick={() => void download('json')}>
          {t('settings.exportJson')}
        </Button>
        <Button type="button" variant="outline" disabled={busy !== undefined} onClick={() => void download('csv')}>
          {t('settings.exportCsv')}
        </Button>
      </div>
      {error && <p role="alert" className="text-sm text-destructive">{t(error)}</p>}
    </section>
  )
}
