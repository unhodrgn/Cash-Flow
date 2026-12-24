import { useTranslation } from 'react-i18next'
import { buttonVariants } from '@/components/ui/button'
import { cn } from '@/lib/utils'
import { oauthStartUrl } from './oauthUrl'
import { useAuthConfig } from './useAuthConfig'

/** Plain links: the API starts the OAuth redirect. `invite` lets a new user sign up this way. */
export function OAuthButtons({ invite }: { invite?: string }) {
  const { t } = useTranslation()
  const config = useAuthConfig()
  const providers = (['google', 'kakao'] as const).filter((p) =>
    p === 'google' ? config.google_enabled : config.kakao_enabled,
  )
  if (providers.length === 0) return null
  return (
    <div className="flex flex-col gap-2">
      {providers.map((p) => (
        <a
          key={p}
          href={oauthStartUrl(p, 'login', invite)}
          className={cn(buttonVariants({ variant: 'outline' }), 'w-full')}
        >
          {t('auth.continueWith', { provider: p === 'google' ? 'Google' : 'Kakao' })}
        </a>
      ))}
    </div>
  )
}
