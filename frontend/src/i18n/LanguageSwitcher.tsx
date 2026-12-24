import { useQueryClient } from '@tanstack/react-query'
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
import { api } from '@/lib/api/client'
import { changeLocale, locales, type Locale } from '.'
import { localeNames } from './options'

export function LanguageSwitcher() {
  const { t, i18n } = useTranslation()
  const queryClient = useQueryClient()
  const current = i18n.resolvedLanguage as Locale

  async function select(locale: Locale) {
    await changeLocale(locale)
    // Logged in: remember the language on the account too.
    if (queryClient.getQueryData(['me'])) {
      try {
        // keepalive: a language file that is gone after a deploy reloads the page meanwhile.
        const { data } = await api.PATCH('/api/v1/me', { body: { locale }, keepalive: true })
        if (data) queryClient.setQueryData(['me'], data)
      } catch {
        // Offline: the language is already changed locally.
      }
    }
  }

  return (
    <DropdownMenu>
      <DropdownMenuTrigger render={<Button variant="ghost" aria-label={t('settings.language')} />}>
        <Languages aria-hidden />
        <span className="hidden sm:inline" aria-hidden>
          {localeNames[current]}
        </span>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuRadioGroup value={current} onValueChange={(v) => void select(v as Locale)}>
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
