import { ChevronDown } from 'lucide-react'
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
      {/* The arrow of the browser would touch the round corner. */}
      <div className="relative">
        <select
          id={id}
          aria-invalid={error ? true : undefined}
          aria-describedby={error ? errorId : undefined}
          className="h-12 w-full appearance-none rounded-lg border border-input bg-transparent pr-10 pl-3.5 text-base transition-colors duration-200 ease-spring outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 disabled:pointer-events-none disabled:cursor-not-allowed disabled:bg-input/50 disabled:opacity-50 aria-invalid:border-destructive aria-invalid:ring-3 aria-invalid:ring-destructive/20 desk:text-sm dark:bg-input/30 dark:disabled:bg-input/80 dark:aria-invalid:border-destructive/50 dark:aria-invalid:ring-destructive/40"
          {...props}
        >
          {options.map((o) => (
            <option key={o.value} value={o.value} className="bg-popover text-popover-foreground">
              {o.label}
            </option>
          ))}
        </select>
        <ChevronDown aria-hidden className="pointer-events-none absolute top-1/2 right-3.5 size-4 -translate-y-1/2 text-muted-foreground" />
      </div>
      {error && (
        <p id={errorId} className="text-sm text-destructive">
          {t(`fieldErrors.${error}`, { defaultValue: t('fieldErrors.invalid') })}
        </p>
      )}
    </div>
  )
}
