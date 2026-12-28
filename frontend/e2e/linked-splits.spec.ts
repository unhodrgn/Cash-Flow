import { execFileSync } from 'node:child_process'
import { expect, test, type Page } from '@playwright/test'

const databaseUrl =
  process.env.E2E_DATABASE_URL ?? 'postgres://cashflow:cashflow@127.0.0.1:5433/cashflow'
const appDatabaseUrl =
  process.env.E2E_APP_DATABASE_URL ??
  'postgres://cashflow_app:cashflow_app@127.0.0.1:5433/cashflow'
const webOrigin = 'http://localhost:15173'
const password = 'correct horse battery'

function createInviteCode(): string {
  const out = execFileSync('../backend/target/debug/create_invite', [], {
    encoding: 'utf8',
    env: {
      ...process.env,
      DATABASE_URL: databaseUrl,
      APP_DATABASE_URL: appDatabaseUrl,
      APP_FRONTEND_ORIGIN: webOrigin,
    },
  })
  const match = out.match(/^code:\s+(\S+)/m)
  if (!match?.[1]) {
    throw new Error(`Could not parse invite code from output:\n${out}`)
  }
  return match[1]
}

async function signupAndAddBank(page: Page, name: string, email: string) {
  const inviteCode = createInviteCode()
  await page.goto(`/signup?invite=${inviteCode}`)
  await page.getByLabel('Display name').fill(name)
  await page.getByLabel('Email').fill(email)
  await page.getByLabel('Password', { exact: true }).fill(password)
  await page.getByLabel('Currency').selectOption('KRW')
  await page.getByRole('button', { name: 'Create account' }).click()
  await expect(page.getByRole('heading', { name: `Hello, ${name}` })).toBeVisible()
  await page.getByLabel('Name').fill('Woori')
  await page.getByRole('textbox', { name: 'Opening balance' }).fill('1000000')
  await page.getByRole('button', { name: 'Save' }).click()
  await expect(page).toHaveURL(/\/accounts$/)
}

async function deleteAccount(page: Page) {
  await page.getByRole('link', { name: 'Settings' }).click()
  await page.getByRole('button', { name: 'Delete account' }).click()
  await page.getByLabel('Password', { exact: true }).fill(password)
  await page.getByRole('button', { name: 'Delete my account permanently' }).click()
  await expect(page.getByRole('heading', { name: 'Log in' })).toBeVisible()
}

test('linked splits: invite redirect, shared bill approval, no ping-pong, repayment settles to 0', async ({
  browser,
}) => {
  const ts = Date.now()
  const emailA = `splits-a-${ts}@example.com`
  const emailB = `splits-b-${ts}@example.com`

  const contextA = await browser.newContext({ locale: 'en-US', timezoneId: 'Asia/Seoul' })
  const contextB = await browser.newContext({ locale: 'en-US', timezoneId: 'Asia/Seoul' })
  const pageA = await contextA.newPage()
  const pageB = await contextB.newPage()

  try {
    // 1. Sign up Long (A) and Minh (B) and add KRW bank accounts.
    await signupAndAddBank(pageA, 'Long', emailA)
    await signupAndAddBank(pageB, 'Minh', emailB)

    // 2. A adds Minh and generates a link invite.
    await pageA.getByRole('link', { name: 'People' }).click()
    await pageA.getByRole('button', { name: 'Add person' }).click()
    await pageA.getByLabel('Name').fill('Minh')
    await pageA.getByRole('button', { name: 'Save' }).click()
    await pageA.getByRole('link', { name: /Minh/ }).click()
    await pageA.getByRole('button', { name: 'Create link invite' }).click()
    const inviteUrl = await pageA.getByLabel('Link Cash Flow account').inputValue()
    expect(inviteUrl).toContain('/people/link?code=')

    // 3. B logs out, opens invite link directly -> redirected to login -> returns to link page -> confirms.
    await pageB.getByRole('link', { name: 'Settings' }).click()
    await pageB.getByRole('button', { name: 'Log out', exact: true }).click()
    await expect(pageB.getByRole('heading', { name: 'Log in' })).toBeVisible()
    await pageB.goto(inviteUrl)
    await expect(pageB.getByRole('heading', { name: 'Log in' })).toBeVisible()
    await pageB.getByLabel('Email').fill(emailB)
    await pageB.getByLabel('Password', { exact: true }).fill(password)
    await pageB.getByRole('button', { name: 'Log in' }).click()
    await expect(pageB.getByText('Long wants to link ledgers with you.')).toBeVisible()
    await pageB.getByRole('button', { name: 'Confirm link' }).click()
    await expect(pageB.getByText('Linked with Long')).toBeVisible()

    // 4. A records a shared bill (total ₩60,000, Minh's part ₩30,000).
    await pageA.getByRole('link', { name: 'Home' }).click()
    await pageA.getByLabel('Other kinds').selectOption('shared_expense')
    await pageA.getByRole('textbox', { name: 'Total' }).fill('60000')
    await pageA.getByLabel('Description').fill('E2E BBQ')
    await pageA.getByRole('button', { name: 'All', exact: true }).click()
    await pageA.getByRole('button', { name: 'Food', exact: true }).click()
    await pageA.getByLabel('Friend 1', { exact: true }).selectOption({ label: 'Minh' })
    await pageA.getByRole('textbox', { name: 'Part of friend 1' }).fill('30000')
    await pageA.getByRole('button', { name: 'Save' }).click()
    await expect(pageA.getByRole('status')).toContainText('₩60,000')

    // 5. B sees notification badge, opens /splits via notification, chooses Food, accepts.
    await pageB.goto('/')
    await expect(pageB.getByTestId('unread-badge')).toHaveText('1')
    await pageB.getByRole('link', { name: /Notifications \(1 unread\)/ }).click()
    await expect(pageB.getByText(/Long shared Shared bill: E2E BBQ \(₩30,000\)/)).toBeVisible()
    await pageB.getByText(/Long shared Shared bill: E2E BBQ \(₩30,000\)/).click()
    await expect(pageB).toHaveURL(/\/splits$/)
    await pageB.getByLabel('Category').selectOption('food')
    await pageB.getByRole('button', { name: 'Accept' }).click()
    await expect(pageB.getByText('No shared entries waiting for review.')).toBeVisible()

    await pageB.getByRole('link', { name: 'People' }).click()
    await expect(pageB.getByRole('link', { name: /Long/ })).toContainText('You owe ₩30,000')

    // 6. A has NO reverse pending split (zero ping-pong) and sees Minh owes ₩30,000.
    await pageA.getByRole('link', { name: 'People' }).click()
    await expect(pageA.getByRole('link', { name: /Minh/ })).toContainText('Owes you ₩30,000')
    await pageA.getByRole('link', { name: /Shared splits/ }).click()
    await expect(pageA.getByText('No shared entries waiting for review.')).toBeVisible()

    // 7. B repays ₩30,000 to Long.
    await pageB.getByRole('link', { name: /Long/ }).click()
    await pageB.getByRole('link', { name: 'Repay a debt' }).click()
    await pageB.getByRole('textbox', { name: 'Principal' }).fill('30000')
    await pageB.getByRole('button', { name: 'Save' }).click()
    await expect(pageB.getByRole('status')).toContainText('₩30,000')

    // 8. A accepts repayment into Woori -> both balances settle to Nothing owed.
    await pageA.goto('/splits')
    await pageA.getByLabel('Account').selectOption({ label: 'Woori (KRW · Bank account)' })
    await pageA.getByRole('button', { name: 'Accept' }).click()
    await expect(pageA.getByText('No shared entries waiting for review.')).toBeVisible()

    await pageA.getByRole('link', { name: 'People' }).click()
    await expect(pageA.getByRole('heading', { name: 'People' })).toBeVisible()
    await expect(pageA.getByRole('link', { name: /^Minh/ })).toContainText('Nothing owed')
    await pageB.getByRole('link', { name: 'People' }).click()
    await expect(pageB.getByRole('heading', { name: 'People' })).toBeVisible()
    await expect(pageB.getByRole('link', { name: /^Long/ })).toContainText('Nothing owed')

    // 9. Clean up both test accounts.
    await deleteAccount(pageA)
    await deleteAccount(pageB)
  } finally {
    await contextA.close()
    await contextB.close()
  }
})
