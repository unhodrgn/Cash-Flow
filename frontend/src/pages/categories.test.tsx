import { bodies, click, describedBy, failure, json, me, renderAt, serve, type } from '@/test/app'
import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { focusManager } from '@tanstack/react-query'
import { expect, it } from 'vitest'
import i18n from '@/i18n'
import type { components } from '@/lib/api/schema'

type Category = components['schemas']['Category']

const LIST = 'GET /api/v1/categories'
const CREATE = 'POST /api/v1/categories'
const patchOf = (key: string) => `PATCH /api/v1/categories/${key}`

const signedIn = { 'GET /api/v1/me': () => json(200, me) }
const expense = (key: string, over: Partial<Category> = {}): Category => ({ key, kind: 'expense', archived: false, name: null, parent_key: null, ...over })
const child = (key: string, over: Partial<Category> = {}) => expense(key, { parent_key: 'living', ...over })
const defaults = [
  expense('rent'), expense('living'), child('food'), child('coffee'), expense('fees_interest'), expense('uncategorised'),
  expense('salary', { kind: 'income' }),
]
const button = (name: string) => screen.getByRole('button', { name }) as HTMLButtonElement
const section = (name: string) => within(screen.getByRole('heading', { name }).closest('section')!)
const offline = () => Promise.reject(new TypeError('offline'))

/** Keeps the categories like the server does; `answer` replaces the answer of a write, which still arrives. */
function server(list: Category[], answer?: () => Response | Promise<Response>) {
  const patches = list.map((c) => [
    patchOf(c.key),
    (body: unknown) => {
      list = list.map((x) => (x.key === c.key ? { ...x, ...(body as object) } : x))
      return answer?.() ?? json(200, list.find((x) => x.key === c.key))
    },
  ])
  serve({
    ...signedIn,
    [LIST]: () => json(200, list),
    [CREATE]: (body) => {
      const added = expense('c_1', body as object)
      list = [...list, added]
      return json(201, added)
    },
    ...Object.fromEntries(patches),
  })
}

async function openCategories() {
  renderAt('/categories')
  await screen.findByRole('heading', { name: 'Expenses' })
}

it('settings lead to the categories, children under their parent', async () => {
  server([...defaults, child('clothing', { archived: true }), expense('old', { name: 'Old', archived: true })])
  renderAt('/settings')
  fireEvent.click(await screen.findByRole('link', { name: 'Categories' }))
  await screen.findByRole('heading', { name: 'Expenses' })
  const living = section('Expenses').getByText('Living costs').closest('li')!
  expect(within(living).getAllByRole('listitem').map((li) => li.textContent)).toEqual(['FoodEdit', 'Coffee & drinksEdit'])
  expect(section('Income').getAllByRole('listitem').map((li) => li.textContent)).toEqual(['SalaryEdit'])
  expect(section('Expenses').queryByText('Salary')).toBeNull()
  const details = screen.getByText('Archived').closest('details')!
  expect(details.open).toBe(false)
  expect(within(details).getByText('Living costs › Clothing')).toBeTruthy()
  expect(within(details).getByText('Old')).toBeTruthy()
  expect(section('Expenses').queryByText('Old')).toBeNull()
})

it('renamed default shows the new name in every language', async () => {
  server(defaults)
  await openCategories()
  click('Edit: Food')
  expect(describedBy('Name')).toEqual(['A new name shows in every language'])
  type('Name', 'Meals')
  click('Rename')
  expect(await screen.findByRole('button', { name: 'Edit: Meals' })).toBeTruthy()
  expect(await screen.findByText('Saved')).toBeTruthy()
  expect(describedBy('Name')).not.toContain('A new name shows in every language')
  await act(() => i18n.changeLanguage('ko'))
  expect(screen.getByText('Meals')).toBeTruthy()
  expect(screen.queryByText('식비')).toBeNull()
  expect(bodies(patchOf('food'))).toEqual([{ name: 'Meals' }])
})

it('default name follows the language', async () => {
  server(defaults)
  await openCategories()
  click('Edit: Food')
  expect(button('Rename').disabled).toBe(true)
  type('Name', 'Meals')
  expect(button('Rename').disabled).toBe(false)
  type('Name', 'Food ')
  expect(button('Rename').disabled).toBe(true)
  await act(() => i18n.changeLanguage('ko'))
  expect(screen.getByText('식비')).toBeTruthy()
  expect(screen.queryByText('Food')).toBeNull()
})

it('edits one row at a time', async () => {
  server(defaults)
  await openCategories()
  click('Edit: Food')
  type('Name', 'Meals')
  click('Edit: Rent')
  expect(screen.getAllByLabelText('Name')).toHaveLength(1)
  expect((screen.getByLabelText('Name') as HTMLInputElement).value).toBe('Rent')
  expect(button('Edit: Food').getAttribute('aria-expanded')).toBe('false')
  click('Edit: Rent')
  expect(screen.queryByLabelText('Name')).toBeNull()
})

it('system categories cannot be changed', async () => {
  server(defaults)
  await openCategories()
  for (const name of ['Fees & interest', 'Uncategorised']) {
    expect(within(section('Expenses').getByText(name).closest('li')!).queryByRole('button')).toBeNull()
  }
})

it('adds a child category', async () => {
  server([...defaults, expense('old', { name: 'Old', archived: true })])
  await openCategories()
  click('Add category')
  const parents = within(screen.getByLabelText('Parent category')).getAllByRole('option').map((o) => o.textContent)
  expect(parents).toEqual(['None', 'Rent', 'Living costs'])
  type('Name', 'Snacks')
  type('Parent category', 'living')
  click('Save')
  const added = await screen.findByText('Snacks')
  expect(within(section('Expenses').getByText('Living costs').closest('li')!).getByText('Snacks')).toBe(added)
  await waitFor(() => expect(screen.queryByLabelText('Name')).toBeNull())
  expect(document.activeElement).toBe(button('Add category'))
  expect(bodies(CREATE)).toEqual([{ kind: 'expense', name: 'Snacks', parent_key: 'living' }])
})

it('income and top-level categories are sent without a parent', async () => {
  server(defaults)
  await openCategories()
  click('Add category')
  type('Name', 'Gifts')
  type('Parent category', 'living')
  type('Type', 'income')
  expect(screen.queryByLabelText('Parent category')).toBeNull()
  click('Save')
  await waitFor(() => expect(section('Income').getByText('Gifts')).toBeTruthy())
  await waitFor(() => expect(screen.queryByLabelText('Name')).toBeNull())
  click('Add category')
  type('Name', 'Pets')
  click('Save')
  await waitFor(() => expect(bodies(CREATE)).toEqual([{ kind: 'income', name: 'Gifts' }, { kind: 'expense', name: 'Pets' }]))
})

it.each([
  ['', undefined],
  [', with a lost answer', offline],
  [', with a 502 for a change that arrived', () => failure(502, 'bad_gateway')],
])('archives and unarchives, and keeps the focus on the page%s', async (_, answer) => {
  server(defaults, answer)
  await openCategories()
  click('Edit: Food')
  button('Archive').focus()
  click('Archive')
  const details = (await screen.findByText('Archived')).closest('details')!
  const back = within(details).getByRole('button', { name: 'Unarchive: Living costs › Food, Expenses' })
  await waitFor(() => expect(document.activeElement).toBe(screen.getByRole('heading', { name: 'Expenses' })))
  back.focus()
  fireEvent.click(back)
  const edit = await screen.findByRole('button', { name: 'Edit: Food' })
  await waitFor(() => expect(document.activeElement).toBe(screen.getByRole('heading', { name: 'Expenses' })))
  expect(edit.getAttribute('aria-expanded')).toBe('false')
  expect(screen.queryByText('Archived')).toBeNull()
  expect(screen.queryByRole('alert')).toBeNull()
  expect(bodies(patchOf('food'))).toEqual([{ archived: true }, { archived: false }])
})

it('archiving does not take the focus from where the user went meanwhile', async () => {
  server(defaults)
  await openCategories()
  click('Edit: Food')
  click('Archive')
  button('Add category').focus()
  await screen.findByText('Archived')
  await new Promise((r) => setTimeout(r, 20))
  expect(document.activeElement).toBe(button('Add category'))
})

it('a change that this page did not ask for leaves the focus alone', async () => {
  let list = defaults
  serve({
    ...signedIn,
    [LIST]: () => json(200, list),
    [CREATE]: () => {
      list = [...list, expense('c_1', { name: 'Pets' })]
      return offline()
    },
    [patchOf('living')]: () => failure(409, 'has_children'),
    [patchOf('salary')]: () => {
      list = list.map((c) => (c.key === 'salary' ? { ...c, archived: true } : c))
      return json(200, list.at(-1))
    },
  })
  const reload = () => {
    focusManager.setFocused(false)
    focusManager.setFocused(true)
  }
  await openCategories()
  click('Edit: Salary')
  click('Archive')
  const income = screen.getByRole('heading', { name: 'Income' })
  await waitFor(() => expect(document.activeElement).toBe(income))
  income.blur()
  list = list.filter((c) => c.key !== 'coffee') // changed on another device
  reload()
  await waitFor(() => expect(screen.queryByText('Coffee & drinks')).toBeNull())
  expect(document.activeElement).toBe(document.body)

  click('Edit: Living costs')
  click('Archive')
  await screen.findByText('Archive its subcategories first')
  await waitFor(() => expect(button('Archive').disabled).toBe(false))
  list = list.filter((c) => c.key === 'rent')
  reload()
  await waitFor(() => expect(screen.queryByText('Living costs')).toBeNull())
  expect(document.activeElement).toBe(document.body)

  click('Add category')
  type('Name', 'Pets')
  click('Save')
  await screen.findByText('Pets')
  await screen.findByRole('alert')
  expect(document.activeElement).toBe(document.body)
})

it('archived categories tell their kind', async () => {
  const gifts = { name: 'Gifts', archived: true }
  server([...defaults, expense('c_1', gifts), expense('c_2', { ...gifts, kind: 'income' })])
  await openCategories()
  const details = within(screen.getByText('Archived').closest('details')!)
  expect(details.getAllByRole('listitem').map((li) => li.textContent)).toEqual(['GiftsExpensesUnarchive', 'GiftsIncomeUnarchive'])
  fireEvent.click(details.getByRole('button', { name: 'Unarchive: Gifts, Income' }))
  await waitFor(() => expect(section('Income').getByText('Gifts')).toBeTruthy())
  expect(bodies(patchOf('c_2'))).toEqual([{ archived: false }])
})

it('a refused archive stays open and tells why', async () => {
  serve({ ...signedIn, [LIST]: () => json(200, defaults), [patchOf('living')]: () => failure(409, 'has_children') })
  await openCategories()
  click('Edit: Living costs')
  click('Archive')
  expect((await screen.findByRole('alert')).textContent).toBe('Archive its subcategories first')
  expect(screen.getByLabelText('Name')).toBeTruthy()
})

it('old categories stay, with a warning, when the reload after a rename fails', async () => {
  let up = true
  serve({
    ...signedIn,
    [LIST]: () => (up ? json(200, defaults) : failure(500, 'internal')),
    [patchOf('rent')]: () => {
      up = false
      return json(200, expense('rent', { name: 'Home' }))
    },
  })
  await openCategories()
  click('Edit: Rent')
  type('Name', 'Home')
  click('Rename')
  expect(await screen.findByRole('button', { name: 'Edit: Home' })).toBeTruthy()
  expect((await screen.findByRole('alert')).textContent).toMatch(/^Couldn't load the latest/)
  expect(screen.getByText('Salary')).toBeTruthy()
})

it('shows an error when the categories do not load', async () => {
  serve({ ...signedIn, [LIST]: () => failure(500, 'internal') })
  renderAt('/categories')
  expect((await screen.findByRole('alert')).textContent).toBe('Something went wrong. Please try again.')
  expect(screen.queryByRole('heading', { name: 'Expenses' })).toBeNull()
})
