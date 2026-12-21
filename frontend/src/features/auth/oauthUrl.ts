export const oauthStartUrl = (provider: 'google' | 'kakao', mode: 'login' | 'link', invite?: string) =>
  `/api/v1/auth/oauth/${provider}/start?mode=${mode}${invite ? `&invite=${encodeURIComponent(invite)}` : ''}`
