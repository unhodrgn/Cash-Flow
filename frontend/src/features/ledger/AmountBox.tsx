import { Camera, Loader2 } from 'lucide-react'
import { useRef, useState, type ComponentProps } from 'react'
import { useTranslation } from 'react-i18next'
import { Button } from '@/components/ui/button'
import { errorFields, errorKey } from '@/lib/api/errors'
import type { components } from '@/lib/api/schema'
import { cn } from '@/lib/utils'
import { MoneyField } from './MoneyField'
import { ReceiptImageError, encodeReceiptImage } from './receiptImage'
import { parseReceiptImage } from './useLedger'

type ParseResult = components['schemas']['ParseResult']

type Props = Omit<ComponentProps<typeof MoneyField>, 'action' | 'className'> & {
  /** What the last receipt gave. */
  result?: ParseResult
  /** Takes what a receipt gave; without it there is no receipt button. */
  onApply?: (result: ParseResult) => void
}

/** The main amount of an entry, with a button that reads it and the rest from a receipt. It never saves. */
export function AmountBox({ result, onApply, ...props }: Props) {
  const { t } = useTranslation()
  const fileRef = useRef<HTMLInputElement>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string>()

  async function handleReceipt(e: React.ChangeEvent<HTMLInputElement>) {
    const file = e.target.files?.[0]
    if (!file || !onApply) return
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
    <div className="flex flex-col gap-2">
      <MoneyField
        {...props}
        placeholder="0"
        className={cn('h-16 rounded-none border-x-0 border-t-0 border-b-2 border-primary-text px-0 text-4xl font-bold tracking-tight tabular-nums placeholder:text-muted-foreground/50 focus-visible:ring-0 aria-invalid:ring-0 desk:text-4xl dark:bg-transparent', onApply && 'pr-14')}
        action={
          onApply && (
            // Over the end of the input.
            <Button type="button" variant="outline" size="icon" disabled={busy} aria-label={t('quickParse.scanReceipt')} onClick={() => fileRef.current?.click()} className="z-1 -ml-14 size-11 self-center rounded-full">
              {busy ? (
                <Loader2 className="size-5 animate-spin motion-reduce:animate-none" aria-hidden />
              ) : (
                <Camera className="size-5" aria-hidden />
              )}
            </Button>
          )
        }
      />
      {onApply && <input ref={fileRef} type="file" accept="image/jpeg,image/png,image/webp" aria-label={t('quickParse.receiptPhoto')} tabIndex={-1} className="sr-only" onChange={(e) => void handleReceipt(e)} />}
      {busy && <p role="status" className="text-sm text-muted-foreground">{t('quickParse.scanning')}</p>}
      {error && <p role="alert" className="text-sm text-destructive">{t(error)}</p>}
      {result && (
        <div role="status" className="flex flex-col gap-1 text-sm text-muted-foreground">
          <p>{t('quickParse.filledAi')}</p>
          {result.warnings.length > 0 && (
            <ul className="list-disc pl-4 text-warning-text">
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
