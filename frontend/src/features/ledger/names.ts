import type { TFunction } from 'i18next'
import type { components } from '@/lib/api/schema'

type Account = components['schemas']['AccountView']
type Category = components['schemas']['Category']

/** The category's name without its parent's. */
export const ownCategoryName = (t: TFunction, c: Category) => c.name ?? t(`categories.${c.key}`)

/** The category's name; a child's comes after its parent's: "Living costs › Food". */
export function categoryName(t: TFunction, categories: Category[], category: Category): string {
  const parent = categories.find((c) => c.key === category.parent_key)
  return parent ? `${ownCategoryName(t, parent)} › ${ownCategoryName(t, category)}` : ownCategoryName(t, category)
}

export const accountName = (accounts: Account[], id: string) => accounts.find((a) => a.id === id)?.name
