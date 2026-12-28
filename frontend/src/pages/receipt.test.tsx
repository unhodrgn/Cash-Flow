import { cleanup, fireEvent, screen, waitFor } from '@testing-library/react'
import { expect, it } from 'vitest'
import { account, bodies, calls, click, describedBy, entry, json, me, person, picked, renderAt, serve, type } from '@/test/app'

const krw = (amount_minor: number) => ({ amount_minor, currency: 'KRW' })
const accounts = [
  account({ id: 'a1', name: 'Woori', kind: 'bank', currency: 'KRW', balance: krw(100000) }),
  account({ id: 'a2', name: 'Vcb', kind: 'bank', currency: 'VND', balance: { amount_minor: 500000, currency: 'VND' } }),
  account({ id: 'a3', name: 'CashVnd', kind: 'cash', currency: 'VND', balance: { amount_minor: 100000, currency: 'VND' } }),
]
const categories = [
  { key: 'living', kind: 'expense', parent_key: null, name: null, archived: false },
  { key: 'food', kind: 'expense', parent_key: 'living', name: null, archived: false },
  { key: 'uncategorised', kind: 'expense', parent_key: null, name: null, archived: false },
]

function baseHandlers(extra: Record<string, (body: unknown, req: Request) => Response> = {}) {
  return {
    'GET /api/v1/me': () => json(200, me),
    'GET /api/v1/accounts': () => json(200, accounts),
    'GET /api/v1/counterparties': () => json(200, [person({ id: 'p1', name: 'Minh' })]),
    'GET /api/v1/categories': () => json(200, categories),
    'GET /api/v1/entries': () => json(200, { items: [] }),
    ...extra,
  }
}

const tinyPng = Uint8Array.from([
  0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d,
  0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
  0x08, 0x04, 0x00, 0x00, 0x00, 0xb5, 0x1c, 0x0c, 0x02, 0x00, 0x00, 0x00,
  0x0b, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0x64, 0xf8, 0x0f, 0x00,
  0x01, 0x05, 0x01, 0x02, 0xc7, 0x18, 0xe3, 0x66, 0x00, 0x00, 0x00, 0x00,
  0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
])

/** Chooses a receipt photo that the server reads as `draft`. */
async function scan(draft: object, warnings: string[] = [], extra = {}) {
  serve(baseHandlers({
    'POST /api/v1/entries/parse-receipt': () =>
      json(200, {
        source: 'ai',
        draft: { type: 'expense', occurred_on: '2026-12-24', description: '', amount_minor: 5000, currency: 'KRW', account_id: 'a1', second_account_id: null, category_key: null, counterparty_id: null, others: [], ...draft },
        warnings,
      }),
    ...extra,
  }))
  renderAt('/')
  fireEvent.change(await screen.findByLabelText('Receipt photo'), { target: { files: [new File([tinyPng], 'receipt.png', { type: 'image/png' })] } })
  await screen.findByText('Filled with AI — please review before saving.')
}

it('keeps uncertain category empty instead of guessing from recent entries', async () => {
  const recent = entry(
    { type: 'expense', from: 'a1', paid_by: null, forgiven: null, category: 'food', amount: krw(10000) },
    { id: 'e0', description: 'Mystery', occurred_on: '2026-12-19' },
  )
  await scan({ description: 'Mystery' }, [], { 'GET /api/v1/entries': () => json(200, { items: [recent] }) })
  expect((screen.getByLabelText('Amount') as HTMLInputElement).value).toBe('5000')
  expect(picked('Category')).toEqual([])
})

it('clears mismatched default account on ambiguous foreign currency and says why', async () => {
  await scan({ description: 'phở', amount_minor: 65000, currency: 'VND', account_id: null, category_key: 'food' }, ['ambiguous_currency_account'])
  expect(screen.getByText('Multiple or no open accounts match this currency. Please choose an account.')).toBeTruthy()
  expect((screen.getByLabelText('Paid from') as HTMLSelectElement).value).toBe('')
  expect((screen.getByLabelText('Amount') as HTMLInputElement).value).toBe('65000')
  expect(calls()).not.toContain('POST /api/v1/entries')
})

it('takes no sentence, and no receipt when editing an existing entry', async () => {
  const existing = entry(
    { type: 'expense', from: 'a1', paid_by: null, forgiven: null, category: 'food', amount: krw(9500) },
    { id: 'e1', description: 'Lunch', occurred_on: '2026-12-20' },
  )
  serve(baseHandlers({ 'GET /api/v1/entries/e1': () => json(200, existing) }))
  renderAt('/')
  const amount = await screen.findByLabelText('Amount')
  // The number pad of a phone.
  expect(amount.getAttribute('inputmode')).toBe('decimal')
  type('Amount', 'lunch 9500')
  click('Save')
  expect(describedBy('Amount')).toEqual(['Invalid'])
  expect(calls().filter((c) => c.startsWith('POST'))).toEqual([])
  cleanup()

  renderAt('/entries/e1')
  await screen.findByRole('button', { name: 'Save' })
  expect(screen.queryByRole('button', { name: 'Scan receipt' })).toBeNull()
  expect(screen.queryByLabelText('Receipt photo')).toBeNull()
})

it('uploading a valid PNG receipt calls parse-receipt, prefills EntryForm, and resets input without posting', async () => {
  serve(
    baseHandlers({
      'POST /api/v1/entries/parse-receipt': () =>
        json(200, {
          source: 'ai',
          draft: {
            type: 'expense',
            occurred_on: '2026-12-21',
            description: 'Cafe Receipt',
            amount_minor: 6800,
            currency: 'KRW',
            account_id: 'a1',
            second_account_id: null,
            category_key: 'food',
            counterparty_id: null,
            others: [],
          },
          warnings: [],
        }),
    }),
  )

  renderAt('/')
  const input = (await screen.findByLabelText('Receipt photo')) as HTMLInputElement
  const file = new File([tinyPng], 'receipt.png', { type: 'image/png' })
  fireEvent.change(input, { target: { files: [file] } })

  await waitFor(() =>
    expect(bodies('POST /api/v1/entries/parse-receipt')).toEqual([
      { image_base64: expect.stringContaining('data:image/png;base64,') },
    ]),
  )
  expect(calls()).not.toContain('POST /api/v1/entries')
  expect(await screen.findByText('Filled with AI — please review before saving.')).toBeTruthy()
  expect((screen.getByLabelText('Amount') as HTMLInputElement).value).toBe('6800')
  expect((screen.getByLabelText('Description') as HTMLInputElement).value).toBe('Cafe Receipt')
  expect(picked('Category')).toEqual(['Food'])
  expect((screen.getByLabelText('Paid from') as HTMLSelectElement).value).toBe('a1')
  expect((screen.getByLabelText('Date') as HTMLInputElement).value).toBe('2026-12-21')
  expect(input.value).toBe('')
})

it('rejects non-image receipt uploads locally without calling the API', async () => {
  serve(baseHandlers())

  renderAt('/')
  const input = (await screen.findByLabelText('Receipt photo')) as HTMLInputElement
  const svg = new File(['<svg></svg>'], 'bad.svg', { type: 'image/svg+xml' })
  fireEvent.change(input, { target: { files: [svg] } })

  expect((await screen.findByRole('alert')).textContent).toBe(
    'Please choose a JPEG, PNG, or WebP receipt image.',
  )
  expect(calls()).not.toContain('POST /api/v1/entries/parse-receipt')
  expect(input.value).toBe('')
})

it('shows localized errors for ai_not_configured and ai_quota_reached on receipt upload', async () => {
  serve(
    baseHandlers({
      'POST /api/v1/entries/parse-receipt': () =>
        json(503, { error: { code: 'ai_not_configured' } }),
    }),
  )

  renderAt('/')
  const input = (await screen.findByLabelText('Receipt photo')) as HTMLInputElement
  fireEvent.change(input, {
    target: { files: [new File([tinyPng], 'receipt.png', { type: 'image/png' })] },
  })
  expect((await screen.findByRole('alert')).textContent).toBe(
    'AI receipt scanning is not enabled on this server.',
  )
  cleanup()

  serve(
    baseHandlers({
      'POST /api/v1/entries/parse-receipt': () =>
        json(429, { error: { code: 'ai_quota_reached' } }),
    }),
  )

  renderAt('/')
  const input2 = (await screen.findByLabelText('Receipt photo')) as HTMLInputElement
  fireEvent.change(input2, {
    target: { files: [new File([tinyPng], 'receipt.png', { type: 'image/png' })] },
  })
  expect((await screen.findByRole('alert')).textContent).toBe(
    "You've reached today's AI limit. Try again tomorrow or enter the details manually.",
  )
})

it('maps backend 422 image_base64 validation errors to receipt messages', async () => {
  serve(
    baseHandlers({
      'POST /api/v1/entries/parse-receipt': () =>
        json(422, { error: { code: 'validation', fields: { image_base64: 'invalid' } } }),
    }),
  )

  renderAt('/')
  const input = (await screen.findByLabelText('Receipt photo')) as HTMLInputElement
  fireEvent.change(input, {
    target: { files: [new File([tinyPng], 'fake.jpg', { type: 'image/jpeg' })] },
  })
  expect((await screen.findByRole('alert')).textContent).toBe(
    'Please choose a JPEG, PNG, or WebP receipt image.',
  )
  cleanup()

  serve(
    baseHandlers({
      'POST /api/v1/entries/parse-receipt': () =>
        json(422, { error: { code: 'validation', fields: { image_base64: 'too_large' } } }),
    }),
  )

  renderAt('/')
  const input2 = (await screen.findByLabelText('Receipt photo')) as HTMLInputElement
  fireEvent.change(input2, {
    target: { files: [new File([tinyPng], 'huge.png', { type: 'image/png' })] },
  })
  expect((await screen.findByRole('alert')).textContent).toBe(
    'This image is too large (max 4 MB after compression).',
  )
})

it('shows reading status and disables scan button while parsing receipt', async () => {
  let resolveRequest!: (res: Response) => void
  const pending = new Promise<Response>((resolve) => {
    resolveRequest = resolve
  })
  serve(baseHandlers({ 'POST /api/v1/entries/parse-receipt': () => pending as unknown as Response }))

  renderAt('/')
  const input = (await screen.findByLabelText('Receipt photo')) as HTMLInputElement
  fireEvent.change(input, {
    target: { files: [new File([tinyPng], 'receipt.png', { type: 'image/png' })] },
  })

  expect(await screen.findByText('Reading receipt…')).toBeTruthy()
  expect((screen.getByRole('button', { name: 'Scan receipt' }) as HTMLButtonElement).disabled).toBe(true)

  resolveRequest(
    json(200, {
      source: 'ai',
      draft: {
        type: 'expense',
        occurred_on: '2026-12-24',
        description: 'Coffee',
        amount_minor: 4500,
        currency: 'KRW',
        account_id: 'a1',
        second_account_id: null,
        category_key: 'food',
        counterparty_id: null,
        others: [],
      },
      warnings: [],
    }),
  )

  expect(await screen.findByText('Filled with AI — please review before saving.')).toBeTruthy()
  expect(screen.queryByText('Reading receipt…')).toBeNull()
  expect((screen.getByRole('button', { name: 'Scan receipt' }) as HTMLButtonElement).disabled).toBe(false)
})
