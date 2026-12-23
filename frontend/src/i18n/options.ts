import type { Locale } from '.'

export const currencies = ['KRW', 'VND', 'CNY', 'USD']

// Each language is named in its own language.
export const localeNames: Record<Locale, string> = { vi: 'Tiếng Việt', ko: '한국어', en: 'English', zh: '中文' }

/** Decimals of each currency's minor unit. */
export const minorUnits: Record<string, number> = { KRW: 0, VND: 0, CNY: 2, USD: 2 }

// The account kinds a user can create.
export const cashKinds = ['bank', 'cash', 'wallet']
export const debtKinds = ['credit_card', 'loan']
export const assetKinds = [...cashKinds, 'deposit', 'other_asset']
export const accountKinds = [...assetKinds, ...debtKinds]

export const categoryKinds = ['expense', 'income']
/** The app posts to these itself, so they cannot be changed. */
export const systemCategories = ['uncategorised', 'fees_interest']
