import i18n from '@/i18n'

/** Also sends the UI language and time zone: a new OAuth user starts with them. */
export const oauthStartUrl = (provider: 'google' | 'kakao', mode: 'login' | 'link', invite?: string) =>
  `/api/v1/auth/oauth/${provider}/start?mode=${mode}${invite ? `&invite=${encodeURIComponent(invite)}` : ''}` +
  `&locale=${encodeURIComponent(i18n.resolvedLanguage ?? 'en')}&tz=${encodeURIComponent(Intl.DateTimeFormat().resolvedOptions().timeZone)}`
