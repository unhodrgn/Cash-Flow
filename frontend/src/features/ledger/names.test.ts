import { expect, it } from 'vitest'
import i18n from '@/i18n'
import { account } from '@/test/app'
import { accountName, categoryName } from './names'

const living = { key: 'living', kind: 'expense', archived: false }
const food = { key: 'food', kind: 'expense', archived: false, parent_key: 'living' }

it('names a category', () => {
  const { t } = i18n
  expect(categoryName(t, [living, food], living)).toBe('Living costs')
  expect(categoryName(t, [living, food], food)).toBe('Living costs › Food')
  expect(categoryName(t, [{ ...living, name: 'Home' }, food], food)).toBe('Home › Food')
  expect(categoryName(t, [living, food], { ...food, name: 'Lunch' })).toBe('Living costs › Lunch')
})

it('names an account', () => {
  expect(accountName([account(), account({ id: 'a2', name: 'Visa' })], 'a2')).toBe('Visa')
})
