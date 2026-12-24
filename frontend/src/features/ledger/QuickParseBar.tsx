import { Camera } from 'lucide-react'
import { useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { errorFields, errorKey } from '@/lib/api/errors'
import type { components } from '@/lib/api/schema'
import { ReceiptImageError, encodeReceiptImage } from './receiptImage'
import { parseEntryText, parseReceiptImage } from './useLedger'

type ParseResult = components['schemas']['ParseResult']

/** Separate form above EntryForm so pressing Enter only parses and prefills, never saves. */
export function QuickParseBar({
  result,
  onApply,
}: {
  result?: ParseResult
  onApply: (result: ParseResult) => void
}) {
  const { t } = useTranslation()
  const fileRef = useRef<HTMLInputElement>(null)
  const [text, setText] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string>()

  async function runParse(e: React.SyntheticEvent) {
    e.preventDefault()
    const trimmed = text.trim()
    if (!trimmed) return
    setBusy(true)
    setError(undefined)
    try {
      const { data, error: err } = await parseEntryText(trimmed)
      if (!data) {
        setError(errorKey(err))
        return
      }
      onApply(data)
      setText('')
    } catch {
      setError('errors.unknown')
    } finally {
      setBusy(false)
    }
  }

  async function handleReceipt(e: React.ChangeEvent<HTMLInputElement>) {
    const file = e.target.files?.[0]
    if (!file) return
    setBusy(true)
    setError(undefined)
    try {
      const imageBase64 = await encodeReceiptImage(file)
      const { data, error: err } = await parseReceiptImage(imageBase64)
      if (!data) {
        const imgErr = errorFields(err).image_base64
        if (imgErr === 'too_large') {
          setError('quickParse.receiptTooLarge')
        } else if (imgErr === 'invalid' || imgErr === 'required') {
          setError('quickParse.receiptInvalid')
        } else {
          setError(errorKey(err))
        }
        return
      }
      onApply(data)
    } catch (err) {
      if (err instanceof ReceiptImageError) {
        setError(err.code === 'too_large' ? 'quickParse.receiptTooLarge' : 'quickParse.receiptInvalid')
      } else {
        setError('errors.unknown')
      }
    } finally {
      setBusy(false)
      if (fileRef.current) fileRef.current.value = ''
    }
  }

  return (
    <div className="flex flex-col gap-2 border-b pb-4">
      <form onSubmit={runParse} className="flex flex-col gap-2">
        <Label htmlFor="quick-parse-input">{t('quickParse.label')}</Label>
        <div className="flex gap-2">
          <Input
            id="quick-parse-input"
            value={text}
            maxLength={500}
            autoComplete="off"
            placeholder={t('quickParse.placeholder')}
            onChange={(e) => setText(e.target.value)}
          />
          <Button type="submit" variant="secondary" disabled={busy || !text.trim()}>
            {t('quickParse.fill')}
          </Button>
          <input
            ref={fileRef}
            type="file"
            accept="image/jpeg,image/png,image/webp"
            aria-label={t('quickParse.scanReceipt')}
            className="sr-only"
            onChange={handleReceipt}
          />
          <Button
            type="button"
            variant="outline"
            disabled={busy}
            onClick={() => fileRef.current?.click()}
            className="shrink-0 gap-1.5"
          >
            <Camera className="size-4" aria-hidden="true" />
            <span>{t('quickParse.scanReceipt')}</span>
          </Button>
        </div>
      </form>
      {error && <p role="alert" className="text-sm text-destructive">{t(error)}</p>}
      {result && (
        <div className="flex flex-col gap-1 text-xs text-muted-foreground">
          <p>{t(result.source === 'ai' ? 'quickParse.filledAi' : 'quickParse.filledLocal')}</p>
          {result.warnings.length > 0 && (
            <ul className="list-disc pl-4 text-amber-700 dark:text-amber-300">
              {result.warnings.map((w) => (
                <li key={w}>{t(`quickParse.warnings.${w}`)}</li>
              ))}
            </ul>
          )}
        </div>
      )}
    </div>
  )
}
