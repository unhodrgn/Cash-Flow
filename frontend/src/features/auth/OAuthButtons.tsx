import { useTranslation } from 'react-i18next'
import { buttonVariants } from '@/components/ui/button'
import { cn } from '@/lib/utils'

/** Plain links: the API starts the OAuth redirect. `invite` lets a new user sign up this way. */
export function OAuthButtons({ invite }: { invite?: string }) {
  const { t } = useTranslation()
  const query = invite ? `?invite=${encodeURIComponent(invite)}` : ''
  return (
    <div className="flex flex-col gap-2">
      {(['google', 'kakao'] as const).map((p) => (
        <a
          key={p}
          href={`/api/v1/auth/oauth/${p}/start${query}`}
          className={cn(buttonVariants({ variant: 'outline' }), 'w-full')}
        >
          {t('auth.continueWith', { provider: p === 'google' ? 'Google' : 'Kakao' })}
        </a>
      ))}
    </div>
  )
}
