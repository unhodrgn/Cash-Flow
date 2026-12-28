import { useQueryClient } from '@tanstack/react-query'
import { useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Button } from '@/components/ui/button'
import { Label } from '@/components/ui/label'
import { api } from '@/lib/api/client'
import { errorKey } from '@/lib/api/errors'
import type { components } from '@/lib/api/schema'

type ImportSummary = components['schemas']['ImportSummary']

function filenameFrom(header: string | null, fallback: string) {
  const match = header?.match(/filename="([^"]+)"/)
  return match?.[1] ?? fallback
}

function triggerDownload(blob: Blob, filename: string) {
  const url = URL.createObjectURL(blob)
  const link = document.createElement('a')
  link.href = url
  link.download = filename
  document.body.appendChild(link)
  link.click()
  link.remove()
  // Defer revocation so Safari / iOS WebKit finishes reading the blob URL.
  window.setTimeout(() => URL.revokeObjectURL(url), 1000)
}

function sumCounts(summary: ImportSummary) {
  const parts = [
    summary.categories,
    summary.counterparties,
    summary.accounts,
    summary.entries,
    summary.fx_overrides,
    summary.budgets,
    summary.recurring_bills,
    summary.planned_cash_items,
  ]
  return {
    imported: parts.reduce((acc, p) => acc + p.imported, 0),
    skipped: parts.reduce((acc, p) => acc + p.skipped, 0),
  }
}

export function ExportSection() {
  const { t } = useTranslation()
  const queryClient = useQueryClient()
  const fileRef = useRef<HTMLInputElement>(null)
  const [busy, setBusy] = useState<'json' | 'csv' | 'import'>()
  const [error, setError] = useState<string>()
  const [importError, setImportError] = useState<string>()
  const [file, setFile] = useState<File | null>(null)
  const [summary, setSummary] = useState<{ imported: number; skipped: number }>()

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

  async function submitImport(e: React.SyntheticEvent) {
    e.preventDefault()
    if (!file) return
    setBusy('import')
    setImportError(undefined)
    setSummary(undefined)
    try {
      let parsed: unknown
      try {
        const text = typeof file.text === 'function' ? await file.text() : await new Response(file).text()
        parsed = JSON.parse(text)
      } catch {
        setImportError('errors.invalid_body')
        return
      }
      const { data, error } = await api.POST('/api/v1/import', {
        body: parsed as components['schemas']['ExportDocument'],
      })
      if (!data) {
        setImportError(errorKey(error))
        return
      }
      setSummary(sumCounts(data))
      setFile(null)
      if (fileRef.current) fileRef.current.value = ''
      await queryClient.invalidateQueries({ queryKey: ['ledger'] })
    } catch {
      setImportError('errors.unknown')
    } finally {
      setBusy(undefined)
    }
  }

  return (
    <section className="flex flex-col gap-3 border-t pt-6">
      <h2 className="text-lg font-semibold">{t('settings.dataTitle')}</h2>
      <div className="flex flex-col gap-2">
        <Button type="button" variant="outline" disabled={busy !== undefined} onClick={() => void download('json')}>
          {t('settings.exportJson')}
        </Button>
        <Button type="button" variant="outline" disabled={busy !== undefined} onClick={() => void download('csv')}>
          {t('settings.exportCsv')}
        </Button>
      </div>
      {error && <p role="alert" className="text-sm text-destructive">{t(error)}</p>}
      <form onSubmit={submitImport} className="flex flex-col gap-2 border-t pt-4">
        <Label htmlFor="import-json-file">{t('settings.importJson')}</Label>
        <input
          ref={fileRef}
          id="import-json-file"
          type="file"
          accept="application/json,.json"
          className="text-sm file:mr-3 file:rounded-md file:border file:border-input file:bg-background file:px-3 file:py-2 file:text-sm file:font-medium"
          onChange={(e) => {
            setFile(e.target.files?.[0] ?? null)
            setImportError(undefined)
            setSummary(undefined)
          }}
        />
        <Button type="submit" variant="outline" disabled={busy !== undefined || !file}>
          {t('settings.importButton')}
        </Button>
        {importError && <p role="alert" className="text-sm text-destructive">{t(importError)}</p>}
        {summary && <p role="status" className="text-sm">{t('settings.importDone', summary)}</p>}
      </form>
    </section>
  )
}
