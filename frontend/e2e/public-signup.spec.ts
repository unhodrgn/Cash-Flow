import { expect, test } from '@playwright/test'

test('login and signup adapt to live auth config', async ({ page }) => {
  await page.goto('/login')
  await expect(page.getByRole('heading', { name: 'Log in' })).toBeVisible()
  await expect(page.getByText('No account? You need an invite code.')).toBeVisible()
  await expect(page.getByRole('link', { name: 'Privacy notice' })).toBeVisible()
  await expect(page.getByRole('link', { name: 'Continue with Google' })).toBeHidden()
  await expect(page.getByRole('link', { name: 'Continue with Kakao' })).toBeHidden()
  await expect(page.getByRole('link', { name: 'Forgot password?' })).toBeHidden()

  await page.getByRole('link', { name: 'Create account' }).click()
  await expect(page.getByLabel('Invite code')).toBeVisible()
  await expect(page.getByRole('link', { name: 'Continue with Google' })).toBeHidden()
  await expect(page.getByRole('link', { name: 'Continue with Kakao' })).toBeHidden()
})

test('verify-email waits for explicit click and rejects invalid token', async ({ page }) => {
  await page.goto('/verify-email?token=invalid-token-123')
  await expect(page.getByRole('button', { name: 'Verify email' })).toBeVisible()
  await expect(page.getByRole('alert')).toHaveCount(0)

  await page.getByRole('button', { name: 'Verify email' }).click()
  await expect(page.getByText('This link is invalid, expired, or already used.')).toBeVisible()
})

test('forgot-password and reset-password handle unconfigured email and invalid token', async ({
  page,
}) => {
  await page.goto('/forgot-password')
  await page.getByLabel('Email').fill('someone@example.com')
  await page.getByRole('button', { name: 'Send reset link' }).click()
  await expect(page.getByText('Email delivery is not enabled on this server.')).toBeVisible()

  await page.goto('/reset-password?token=invalid-token-123')
  await page.getByLabel('New password').fill('correct horse battery')
  await page.getByRole('button', { name: 'Save new password' }).click()
  await expect(page.getByText('This link is invalid, expired, or already used.')).toBeVisible()
})
