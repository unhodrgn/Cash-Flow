import { useTranslation } from 'react-i18next'
import { buttonVariants } from '@/components/ui/button'
import { cn } from '@/lib/utils'
import { oauthStartUrl } from './oauthUrl'

/** Plain links: the API starts the OAuth redirect. `invite` lets a new user sign up this way. */
export function OAuthButtons({ invite }: { invite?: string }) {
  const { t } = useTranslation()
  return (
    <div className="flex flex-col gap-2">
      {(['google', 'kakao'] as const).map((p) => (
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
