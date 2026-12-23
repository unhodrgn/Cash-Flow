import type { components } from '@/lib/api/schema'

type CashRow = components['schemas']['CashRow']

/** Every row of the cash-flow table, in its order, and the way its money goes. */
export const cashRows: Record<CashRow, 'in' | 'out'> = {
  income: 'in',
  collected: 'in',
  borrowed: 'in',
  refund: 'in',
  deposit_returned: 'in',
  exchange_in: 'in',
  transfer_in: 'in',
  adjustment_in: 'in',
  expense: 'out',
  card_payment: 'out',
  lent: 'out',
  repaid: 'out',
  deposit_paid: 'out',
  exchange_out: 'out',
  transfer_out: 'out',
  adjustment_out: 'out',
}

export const isCashRow = (name = ''): name is CashRow => Object.hasOwn(cashRows, name)
