import { useId, type ComponentProps } from 'react'
import { useTranslation } from 'react-i18next'
import { Label } from '@/components/ui/label'

type Props = ComponentProps<'select'> & { label: string; error?: string; options: { value: string; label: string }[] }

/** Labelled native select; the field error is linked by aria-describedby like `Field`. */
export function SelectField({ label, error, options, ...props }: Props) {
  const { t } = useTranslation()
  const id = useId()
  const errorId = `${id}-error`
  return (
    <div className="flex flex-col gap-1.5">
      <Label htmlFor={id}>{label}</Label>
      <select
        id={id}
        aria-invalid={error ? true : undefined}
        aria-describedby={error ? errorId : undefined}
        className="h-11 w-full rounded-lg border border-input bg-transparent px-2.5 text-base desk:h-8 desk:text-sm dark:bg-input/30"
        {...props}
      >
        {options.map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </select>
      {error && (
        <p id={errorId} className="text-sm text-destructive">
          {t(`fieldErrors.${error}`, { defaultValue: t('fieldErrors.invalid') })}
        </p>
      )}
    </div>
  )
}
