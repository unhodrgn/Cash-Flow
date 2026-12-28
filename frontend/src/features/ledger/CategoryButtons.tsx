import { useId, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Button } from '@/components/ui/button'
import type { components } from '@/lib/api/schema'
import { cn } from '@/lib/utils'
import { iconOf } from './categoryIcons'
import { categoryName, ownCategoryName } from './names'

type Category = components['schemas']['Category']
type Props = {
  label: string
  error?: string
  /** The key of the chosen one, or ''. */
  value: string
  onChange: (key: string) => void
  /** Those to choose from, the likeliest first. */
  options: Category[]
  /** All of them, for the names of parents. */
  categories: Category[]
  /** Without one the entry cannot be saved; else it goes to "to confirm". */
  required?: boolean
}

const SHOWN = 5

/** The categories as buttons: the first few, and the others on request. A tap on the chosen one clears it. */
export function CategoryButtons({ label, error, value, onChange, options, categories, required }: Props) {
  const { t } = useTranslation()
  const id = useId()
  const [all, setAll] = useState(false)
  const hasMore = options.length > SHOWN + 1
  const shown = all || !hasMore ? options : options.filter((c, i) => i < SHOWN || c.key === value)
  // Two children of different parents may share a name.
  const nameOf = (c: Category) => {
    const name = ownCategoryName(t, c)
    return options.some((o) => o.key !== c.key && ownCategoryName(t, o) === name) ? categoryName(t, categories, c) : name
  }
  const hint = !value && !required
  return (
    <div role="group" data-invalid={error ? true : undefined} aria-labelledby={`${id}-label`} aria-describedby={[error && `${id}-error`, hint && `${id}-hint`].filter(Boolean).join(' ') || undefined} className="flex flex-col gap-1.5">
      <span id={`${id}-label`} className="text-sm leading-none font-medium">{label}</span>
      <div className="flex flex-wrap gap-2">
        {shown.map((c) => {
          const Icon = iconOf(c.key)
          const chosen = c.key === value
          return (
            <Button key={c.key} variant="outline" aria-pressed={chosen} onClick={() => onChange(chosen ? '' : c.key)} className={cn('h-11 max-w-full rounded-full px-3.5 font-normal', chosen && 'border-primary-text bg-accent font-medium text-accent-foreground hover:bg-accent hover:text-accent-foreground dark:border-primary-text dark:bg-accent dark:hover:bg-accent')}>
              <Icon aria-hidden />
              <span className="truncate">{nameOf(c)}</span>
            </Button>
          )
        })}
        {hasMore && (
          <Button variant="ghost" aria-expanded={all} onClick={() => setAll(!all)} className="h-11 rounded-full px-3.5">{t('entry.all')}</Button>
        )}
      </div>
      {hint && <p id={`${id}-hint`} className="text-sm text-muted-foreground">{t('entry.noCategory')}</p>}
      {error && <p id={`${id}-error`} className="text-sm text-destructive">{t(`fieldErrors.${error}`, { defaultValue: t('fieldErrors.invalid') })}</p>}
    </div>
  )
}
