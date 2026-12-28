import { Languages } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { changeLocale, locales, type Locale } from '.'
import { localeNames } from './options'

/** For visitors; the signed-in user has the language in the settings. */
export function LanguageSwitcher() {
  const { t, i18n } = useTranslation()
  const current = (locales.includes(i18n.resolvedLanguage as Locale) ? i18n.resolvedLanguage : i18n.language) as Locale

  return (
    <DropdownMenu>
      <DropdownMenuTrigger render={<Button variant="ghost" aria-label={t('settings.language')} />}>
        <Languages aria-hidden />
        <span className="hidden sm:inline" aria-hidden>
          {localeNames[current]}
        </span>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuRadioGroup value={current} onValueChange={(v) => void changeLocale(v as Locale)}>
          {locales.map((l) => (
            <DropdownMenuRadioItem key={l} value={l} lang={l}>
              {localeNames[l]}
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
