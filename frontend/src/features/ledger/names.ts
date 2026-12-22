import type { TFunction } from 'i18next'
import type { components } from '@/lib/api/schema'

type Account = components['schemas']['AccountView']
type Category = components['schemas']['Category']

/** The category's name; a child's comes after its parent's: "Living costs › Food". */
export function categoryName(t: TFunction, categories: Category[], category: Category): string {
  const own = (c: Category) => c.name ?? t(`categories.${c.key}`)
  const parent = categories.find((c) => c.key === category.parent_key)
  return parent ? `${own(parent)} › ${own(category)}` : own(category)
}

export const accountName = (accounts: Account[], id: string) => accounts.find((a) => a.id === id)?.name
