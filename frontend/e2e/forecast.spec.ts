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

function seoulDatePlus(days: number): string {
  const fmt = new Intl.DateTimeFormat('en-US', {
    timeZone: 'Asia/Seoul',
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  })
  const parts = Object.fromEntries(fmt.formatToParts(new Date()).map((p) => [p.type, p.value]))
  const base = new Date(Date.UTC(Number(parts.year), Number(parts.month) - 1, Number(parts.day) + days))
  return base.toISOString().slice(0, 10)
}

function displayDate(iso: string): string {
  return new Intl.DateTimeFormat('en', { dateStyle: 'medium', timeZone: 'UTC' }).format(new Date(iso))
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
  await page.getByRole('textbox', { name: 'Opening balance' }).fill('500000')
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

test('forecast calendar: shortfall alert, same-day netting, calendar filter, and planned item delete', async ({
  browser,
}) => {
  const ts = Date.now()
  const email = `forecast-${ts}@example.com`
  const today = seoulDatePlus(0)
  const dayPlus2 = seoulDatePlus(2)

  const context = await browser.newContext({ locale: 'en-US', timezoneId: 'Asia/Seoul' })
  const page = await context.newPage()

  try {
    await signupAndAddBank(page, 'Minh', email)

    // Add a recurring bill larger than opening balance on day +2.
    await page.goto('/bills')
    await page.getByRole('button', { name: 'Add bill' }).click()
    await page.getByLabel('Name').fill('Rent')
    await page.getByLabel('Amount').fill('800000')
    await page.getByLabel('Category').selectOption('rent')
    await page.getByLabel('Account').selectOption({ label: 'Woori' })
    await page.getByLabel('Next due date').fill(dayPlus2)
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByRole('listitem').getByText('Rent', { exact: true })).toBeVisible()

    // Open Reports -> Forecast: shortfall alert shows -₩300,000.
    await page.getByRole('link', { name: 'Reports' }).click()
    await page.getByRole('link', { name: 'Forecast' }).click()
    await expect(page).toHaveURL(/\/reports\/forecast$/)
    await expect(page.getByRole('alert')).toContainText('Projected cash shortfall')
    await expect(page.getByText('Recurring bill')).toBeVisible()
    await expect(page.getByText('-₩300,000').first()).toBeVisible()

    // Add same-day planned inflow (once hides Ends on): net becomes +₩700,000, alert clears.
    await page.getByRole('button', { name: 'Add planned item' }).click()
    await page.getByLabel('Frequency').selectOption('once')
    await expect(page.getByLabel('Ends on (optional)')).toBeHidden()
    await page.getByLabel('Name').fill('Salary')
    await page.getByLabel('Direction').selectOption('inflow')
    await page.getByLabel('Amount').fill('1000000')
    await page.getByLabel('Date').fill(dayPlus2)
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByRole('alert')).toHaveCount(0)
    await expect(page.getByText('₩700,000').first()).toBeVisible()

    // Navigate calendar month if dayPlus2 falls in next month, then filter by date and clear.
    if (dayPlus2.slice(0, 7) !== today.slice(0, 7)) {
      await page.getByRole('button', { name: 'Next month' }).click()
    }
    await page.getByRole('button', { name: displayDate(dayPlus2) }).click()
    await expect(page.getByRole('button', { name: 'Show all' })).toBeVisible()
    await page.getByRole('button', { name: 'Show all' }).click()

    // Switch horizon to 60 days.
    await page.getByRole('button', { name: '60 days' }).click()
    await expect(page.getByRole('button', { name: '60 days' })).toHaveAttribute('aria-pressed', 'true')

    // Delete planned inflow -> shortfall banner returns.
    await page.getByRole('button', { name: 'Delete' }).click()
    await page.getByRole('button', { name: 'Confirm delete' }).click()
    await expect(page.getByRole('alert')).toContainText('Projected cash shortfall')
  } finally {
    await deleteAccount(page)
    await context.close()
  }
})
