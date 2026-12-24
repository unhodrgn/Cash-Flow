import { cleanup, fireEvent, screen, waitFor } from '@testing-library/react'
import { expect, it } from 'vitest'
import { bodies, calls, click, failure, json, me, renderAt, serve, type } from '@/test/app'

const unauth = () => failure(401, 'unauthenticated')

it('public signup mode adapts /login and /signup and filters OAuth providers', async () => {
  serve({
    'GET /api/v1/me': unauth,
    'GET /api/v1/auth/config': () =>
      json(200, { signup_mode: 'public', google_enabled: false, kakao_enabled: true, email_enabled: true }),
    'POST /api/v1/auth/signup': () => json(201, me),
  })

  renderAt('/login')
  expect(await screen.findByText(/No account\?/)).toBeTruthy()
  await waitFor(() => expect(screen.queryByText(/You need an invite code/)).toBeNull())
  expect(screen.getByRole('link', { name: 'Forgot password?' }).getAttribute('href')).toBe('/forgot-password')
  expect(screen.getByRole('link', { name: 'Continue with Kakao' })).toBeTruthy()
  expect(screen.queryByRole('link', { name: 'Continue with Google' })).toBeNull()

  cleanup()
  renderAt('/signup')
  await screen.findByRole('heading', { name: 'Create account' })
  await waitFor(() => expect(screen.queryByLabelText('Invite code')).toBeNull())
  type('Display name', 'Minh')
  type('Email', 'minh@example.com')
  type('Password', 'correct horse battery')
  click('Create account')

  expect(await screen.findByText('Hello, Minh')).toBeTruthy()
  const [sentBody] = bodies('POST /api/v1/auth/signup') as Record<string, unknown>[]
  expect(sentBody).toMatchObject({
    display_name: 'Minh',
    email: 'minh@example.com',
    password: 'correct horse battery',
  })
  expect(sentBody.invite_code).toBeUndefined()
})

it('hides all OAuth buttons and forgot-password link when disabled', async () => {
  serve({
    'GET /api/v1/me': unauth,
    'GET /api/v1/auth/config': () =>
      json(200, { signup_mode: 'invite_only', google_enabled: false, kakao_enabled: false, email_enabled: false }),
  })

  renderAt('/login')
  await screen.findByRole('heading', { name: 'Log in' })
  await waitFor(() => {
    expect(screen.queryByRole('link', { name: 'Continue with Google' })).toBeNull()
    expect(screen.queryByRole('link', { name: 'Continue with Kakao' })).toBeNull()
  })
  expect(screen.queryByRole('link', { name: 'Forgot password?' })).toBeNull()
  expect(screen.getByText('No account? You need an invite code.')).toBeTruthy()
})

it('forgot-password shows neutral confirmation and handles email_not_configured', async () => {
  serve({
    'GET /api/v1/me': unauth,
    'POST /api/v1/auth/forgot-password': () => json(200, { ok: true }),
  })

  renderAt('/forgot-password')
  await screen.findByLabelText('Email')
  type('Email', 'user@example.com')
  click('Send reset link')

  expect(await screen.findByText('If an account exists for that email, a password reset link has been sent.')).toBeTruthy()
  expect(bodies('POST /api/v1/auth/forgot-password')).toEqual([{ email: 'user@example.com' }])

  cleanup()
  serve({
    'GET /api/v1/me': unauth,
    'POST /api/v1/auth/forgot-password': () => failure(503, 'email_not_configured'),
  })

  renderAt('/forgot-password')
  await screen.findByLabelText('Email')
  type('Email', 'user@example.com')
  click('Send reset link')

  expect(await screen.findByText('Email delivery is not enabled on this server.')).toBeTruthy()
})

it('reset-password redirects to /login?reset=1 on success and handles manual token errors', async () => {
  serve({
    'GET /api/v1/me': unauth,
    'GET /api/v1/auth/config': () =>
      json(200, { signup_mode: 'public', google_enabled: false, kakao_enabled: false, email_enabled: true }),
    'POST /api/v1/auth/reset-password': () => json(200, { ok: true }),
  })

  renderAt('/reset-password?token=tok123')
  expect(await screen.findByRole('heading', { name: 'Reset password' })).toBeTruthy()
  expect(screen.queryByLabelText('Reset token')).toBeNull()
  type('New password', 'new strong password')
  click('Save new password')

  expect(await screen.findByText('Your password has been updated. Please log in.')).toBeTruthy()
  expect(bodies('POST /api/v1/auth/reset-password')).toEqual([{ token: 'tok123', password: 'new strong password' }])

  cleanup()
  let attempt = 0
  serve({
    'GET /api/v1/me': unauth,
    'POST /api/v1/auth/reset-password': () => {
      attempt += 1
      return attempt === 1 ? failure(422, 'validation', { password: 'too_short' }) : failure(400, 'token_invalid')
    },
  })

  renderAt('/reset-password')
  const tokenInput = await screen.findByLabelText('Reset token')
  type('Reset token', 'manual-tok')
  type('New password', 'short')
  fireEvent.submit(tokenInput.closest('form')!)
  expect(await screen.findByText('Too short')).toBeTruthy()

  type('New password', 'new strong password')
  fireEvent.submit(tokenInput.closest('form')!)
  expect(await screen.findByText('This link is invalid, expired, or already used.')).toBeTruthy()
})

it('verify-email waits for an explicit click before posting and rejects missing token', async () => {
  serve({
    'GET /api/v1/me': unauth,
    'POST /api/v1/auth/verify-email': () => json(200, { ok: true }),
  })

  renderAt('/verify-email?token=vtok123')
  expect(await screen.findByRole('button', { name: 'Verify email' })).toBeTruthy()
  expect(calls()).not.toContain('POST /api/v1/auth/verify-email')

  click('Verify email')
  expect(await screen.findByText('Your email address has been verified.')).toBeTruthy()
  expect(bodies('POST /api/v1/auth/verify-email')).toEqual([{ token: 'vtok123' }])

  cleanup()
  renderAt('/verify-email')
  expect(await screen.findByText('This link is invalid, expired, or already used.')).toBeTruthy()
  expect(screen.queryByRole('button', { name: 'Verify email' })).toBeNull()
})

it('shows verification banner and Settings resend only when email is enabled and unverified', async () => {
  serve({
    'GET /api/v1/me': () => json(200, { ...me, email_verified: false }),
    'GET /api/v1/auth/config': () =>
      json(200, { signup_mode: 'public', google_enabled: false, kakao_enabled: false, email_enabled: true }),
    'POST /api/v1/auth/resend-verification': () => new Response(null, { status: 204 }),
  })

  renderAt('/')
  expect(await screen.findByText('Please verify your email address so you can recover your account if needed.')).toBeTruthy()
  click('Resend verification email')
  expect(await screen.findByText('Verification email sent. Check your inbox.')).toBeTruthy()
  expect(calls()).toContain('POST /api/v1/auth/resend-verification')

  cleanup()
  serve({
    'GET /api/v1/me': () => json(200, { ...me, email_verified: false }),
    'GET /api/v1/auth/config': () =>
      json(200, { signup_mode: 'public', google_enabled: false, kakao_enabled: false, email_enabled: true }),
    'POST /api/v1/auth/resend-verification': () => new Response(null, { status: 204 }),
  })

  renderAt('/settings')
  expect(await screen.findByText('Not verified')).toBeTruthy()
  const buttons = await screen.findAllByRole('button', { name: 'Resend verification email' })
  expect(buttons.length).toBeGreaterThanOrEqual(2)
  fireEvent.click(buttons[buttons.length - 1]!)
  expect(await screen.findByText('Verification email sent. Check your inbox.')).toBeTruthy()
  expect(calls()).toContain('POST /api/v1/auth/resend-verification')

  cleanup()
  serve({
    'GET /api/v1/me': () => json(200, { ...me, email_verified: false }),
    'GET /api/v1/auth/config': () =>
      json(200, { signup_mode: 'invite_only', google_enabled: false, kakao_enabled: false, email_enabled: false }),
  })

  renderAt('/')
  expect(await screen.findByText('Hello, Minh')).toBeTruthy()
  expect(screen.queryByText(/Please verify your email address/)).toBeNull()
})

it('settings hides disabled unlinked OAuth providers and keeps linked ones', async () => {
  serve({
    'GET /api/v1/me': () => json(200, { ...me, identities: [] }),
    'GET /api/v1/auth/config': () =>
      json(200, { signup_mode: 'invite_only', google_enabled: false, kakao_enabled: false, email_enabled: false }),
  })

  renderAt('/settings')
  await screen.findByRole('heading', { name: 'Settings' })
  await waitFor(() => expect(screen.queryByRole('heading', { name: 'Linked logins' })).toBeNull())
  expect(screen.queryByRole('link', { name: 'Link' })).toBeNull()

  cleanup()
  serve({
    'GET /api/v1/me': () => json(200, { ...me, identities: ['google'] }),
    'GET /api/v1/auth/config': () =>
      json(200, { signup_mode: 'invite_only', google_enabled: false, kakao_enabled: false, email_enabled: false }),
  })

  renderAt('/settings')
  expect(await screen.findByRole('heading', { name: 'Linked logins' })).toBeTruthy()
  await waitFor(() => expect(screen.queryByText('Kakao')).toBeNull())
  expect(screen.getByText('Google')).toBeTruthy()
  expect(screen.getByText('Linked')).toBeTruthy()
})

it('reset-password trims whitespace-only URL token and shows manual token input', async () => {
  serve({ 'GET /api/v1/me': unauth })
  renderAt('/reset-password?token=%20%20')
  expect(await screen.findByLabelText('Reset token')).toBeTruthy()
})
