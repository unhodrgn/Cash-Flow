import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { expect, test } from '@playwright/test'

const databaseUrl =
  process.env.E2E_DATABASE_URL ?? 'postgres://cashflow:cashflow@127.0.0.1:5433/cashflow'
const appDatabaseUrl =
  process.env.E2E_APP_DATABASE_URL ??
  'postgres://cashflow_app:cashflow_app@127.0.0.1:5433/cashflow'
const webOrigin = 'http://localhost:15173'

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

test('critical path: privacy, invite signup, accounts, expense, exchange, reports, export/re-import, delete account', async ({
  page,
}, testInfo) => {
  const email = `e2e-${Date.now()}@example.com`
  const password = 'correct horse battery'
  const inviteCode = createInviteCode()

  // 1. Public privacy notice (reachable before login).
  await page.goto('/privacy')
  await expect(page.getByRole('heading', { name: 'Privacy notice' })).toBeVisible()
  await expect(page.getByText(/no end-to-end encryption/i)).toBeVisible()

  // 2. Invite-based sign-up.
  await page.goto(`/signup?invite=${inviteCode}`)
  await page.getByLabel('Display name').fill('E2E Tester')
  await page.getByLabel('Email').fill(email)
  await page.getByLabel('Password', { exact: true }).fill(password)
  await page.getByLabel('Currency').selectOption('KRW')
  await page.getByRole('button', { name: 'Create account' }).click()

  // 3. First account onboarding on Home -> Accounts.
  await expect(page.getByRole('heading', { name: 'Hello, E2E Tester' })).toBeVisible()
  await expect(page.getByRole('heading', { name: "Welcome! Let's add your first account." })).toBeVisible()
  await page.getByLabel('Name').fill('Woori')
  await page.getByRole('textbox', { name: 'Opening balance' }).fill('1000000')
  await page.getByRole('button', { name: 'Save' }).click()

  await expect(page).toHaveURL(/\/accounts$/)
  // The URL changes first; Home stays on screen until the page's code has loaded.
  await expect(page.getByRole('heading', { name: 'Accounts' })).toBeVisible()
  await expect(page.getByText('Woori')).toBeVisible()
  await expect(page.getByText('₩1,000,000')).toBeVisible()

  // 4. Add second account in CNY.
  await page.getByRole('button', { name: 'Add account' }).click()
  await page.getByLabel('Name').fill('Alipay')
  await page.getByLabel('Currency').selectOption('CNY')
  await page.getByRole('textbox', { name: 'Opening balance' }).fill('2000')
  await page.getByRole('button', { name: 'Save' }).click()
  await expect(page.getByText('Alipay')).toBeVisible()
  await expect(page.getByText('CN¥2,000.00')).toBeVisible()

  // 5. Set own CNY->KRW rate (1 CNY = 190 KRW) for deterministic converted totals.
  await page.getByRole('link', { name: 'Settings' }).click()
  await page.getByRole('link', { name: 'Exchange rates' }).click()
  await expect(page.getByRole('heading', { name: 'Exchange rates' })).toBeVisible()
  await page.getByLabel('Currency').selectOption('CNY')
  await page.getByLabel(/1 CNY = .+ KRW/).fill('190')
  await page.getByRole('button', { name: 'Save' }).click()
  await expect(page.getByText(/1 CNY = 190 KRW.*your rate/)).toBeVisible()

  // 6. Record a KRW expense: amount, category, description, Save.
  await page.getByRole('link', { name: 'Home' }).click()
  await page.getByRole('textbox', { name: 'Amount' }).fill('9500')
  await page.getByRole('button', { name: 'All', exact: true }).click()
  await page.getByRole('button', { name: 'Food', exact: true }).click()
  await expect(page.getByRole('button', { name: 'Food', exact: true })).toHaveAttribute('aria-pressed', 'true')
  await page.getByLabel('Description').fill('E2E Lunch')
  await expect(page.getByLabel('Paid from')).toHaveValue(/.+/)
  await page.getByRole('button', { name: 'Save' }).click()
  await expect(page.getByRole('status')).toContainText('₩9,500')

  // 6b. Upload a receipt photo when AI_API_KEY is unset -> clear localized message, no entry posted.
  const tinyPng = Buffer.from(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=',
    'base64',
  )
  await page.getByLabel('Receipt photo').setInputFiles({
    name: 'receipt.png',
    mimeType: 'image/png',
    buffer: tinyPng,
  })
  await expect(page.getByRole('alert')).toContainText(
    'AI receipt scanning is not enabled on this server.',
  )

  // 7. Record a CNY -> KRW currency exchange using the suggested amount button.
  await page.getByLabel('Other kinds').selectOption('exchange')
  await page.getByLabel('From').selectOption({ label: 'Alipay (CNY · Bank account)' })
  await page.getByLabel('To', { exact: true }).selectOption({ label: 'Woori (KRW · Bank account)' })
  await page.getByRole('textbox', { name: 'Amount paid' }).fill('100')
  await expect(page.getByText(/About ₩19,000/)).toBeVisible()
  await page.getByRole('button', { name: 'Use this amount' }).click()
  await page.getByRole('button', { name: 'Save' }).click()
  await expect(page.getByRole('status')).toContainText('Currency exchange')

  // 8. Verify Cash Flow report.
  await page.getByRole('link', { name: 'Reports' }).click()
  await expect(page.getByRole('heading', { name: 'Total in KRW' })).toBeVisible()
  await expect(page.getByText('₩1,009,500').first()).toBeVisible()
  await expect(page.getByText('CN¥1,900.00').first()).toBeVisible()

  // 9. Verify Spending report (expand Living costs to see Food).
  await page.getByRole('link', { name: 'Spending' }).click()
  await page.getByText('Inside Living costs').click()
  await expect(page.getByText('Food').first()).toBeVisible()
  await expect(page.getByText('₩9,500').first()).toBeVisible()

  // 10. Verify Net Worth report.
  await page.getByRole('link', { name: 'Net worth' }).click()
  await expect(page.getByRole('heading', { name: 'Total in KRW' })).toBeVisible()
  await expect(page.getByRole('row', { name: /Net worth/ }).first()).toContainText('₩1,370,500')
  await expect(page.getByText('Woori')).toBeVisible()
  await expect(page.getByText('Alipay')).toBeVisible()

  // 10b. Set a monthly budget on Living costs (9,500 / 10,000 = 95% -> triggers budget_warning).
  await page.getByRole('link', { name: 'Budgets' }).click()
  await page.getByLabel('Category').selectOption('living')
  await page.getByLabel('Monthly limit').fill('10000')
  await page.getByRole('button', { name: 'Save budget' }).click()
  await expect(page.getByText('95%').first()).toBeVisible()
  await expect(page.getByTestId('unread-badge')).toHaveText('1')

  // Open notifications, confirm budget warning, click to mark read and navigate to budgets.
  await page.getByRole('link', { name: /Notifications \(1 unread\)/ }).click()
  await expect(page.getByText(/Living costs reached 95%/)).toBeVisible()
  await page.getByText(/Living costs reached 95%/).click()
  await expect(page).toHaveURL(/\/reports\/budgets\?month=/)
  await expect(page.getByTestId('unread-badge')).toBeHidden()

  // 10c. Create a recurring bill due today and record payment (Woori drops by 30,000).
  await page.getByRole('link', { name: 'Settings' }).click()
  await page.getByRole('link', { name: 'Recurring bills' }).click()
  await page.getByRole('button', { name: 'Add bill' }).click()
  await page.getByLabel('Name').fill('Phone')
  await page.getByLabel('Amount').fill('30000')
  await page.getByLabel('Category').selectOption('telecom')
  await page.getByLabel('Account').selectOption({ label: 'Woori' })
  await page.getByRole('button', { name: 'Save' }).click()
  await expect(page.getByText('Phone', { exact: true })).toBeVisible()
  await page.getByRole('button', { name: 'Record payment' }).click()
  await page.getByRole('button', { name: 'Confirm payment' }).click()
  await expect(page.getByText(/Last paid:/)).toBeVisible()

  // Verify Net Worth reflects the 30,000 bill payment.
  await page.getByRole('link', { name: 'Reports' }).click()
  await page.getByRole('link', { name: 'Net worth' }).click()
  await expect(page.getByRole('row', { name: /Net worth/ }).first()).toContainText('₩1,340,500')

  // 11. Export JSON backup and re-import idempotently.
  await page.getByRole('link', { name: 'Settings' }).click()
  const downloadPromise = page.waitForEvent('download')
  await page.getByRole('button', { name: 'Export JSON backup' }).click()
  const download = await downloadPromise
  const backupPath = testInfo.outputPath('backup.json')
  await download.saveAs(backupPath)

  const backup = JSON.parse(readFileSync(backupPath, 'utf8')) as {
    version: number
    fx_rates?: unknown
    notifications?: unknown
    accounts: unknown[]
    entries: unknown[]
    budgets: unknown[]
    recurring_bills: unknown[]
  }
  expect(backup.version).toBe(1)
  expect(backup.fx_rates).toBeUndefined()
  expect(backup.notifications).toBeUndefined()
  expect(backup.accounts.length).toBeGreaterThanOrEqual(2)
  expect(backup.entries.length).toBeGreaterThanOrEqual(3)
  expect(backup.budgets.length).toBeGreaterThanOrEqual(1)
  expect(backup.recurring_bills.length).toBeGreaterThanOrEqual(1)

  await page.getByLabel('Import JSON backup').setInputFiles(backupPath)
  await page.getByRole('button', { name: 'Import', exact: true }).click()
  await expect(page.getByRole('status')).toHaveText(/Import complete: 0 imported, \d+ skipped\./)

  // Reports are unchanged after re-import.
  await page.getByRole('link', { name: 'Reports' }).click()
  await page.getByRole('link', { name: 'Net worth' }).click()
  await expect(page.getByRole('row', { name: /Net worth/ }).first()).toContainText('₩1,340,500')

  // 12. Delete account and verify sign-in fails afterwards.
  await page.getByRole('link', { name: 'Settings' }).click()
  await page.getByRole('button', { name: 'Delete account' }).click()
  await page.getByLabel('Password', { exact: true }).fill(password)
  await page.getByRole('button', { name: 'Delete my account permanently' }).click()

  await expect(page.getByRole('heading', { name: 'Log in' })).toBeVisible()
  await page.getByLabel('Email').fill(email)
  await page.getByLabel('Password', { exact: true }).fill(password)
  await page.getByRole('button', { name: 'Log in' }).click()
  await expect(page.getByRole('alert')).toContainText('Incorrect email or password')
})
