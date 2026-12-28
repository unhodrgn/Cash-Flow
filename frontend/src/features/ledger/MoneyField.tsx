import { useRef, type ComponentProps } from 'react'
import { useTranslation } from 'react-i18next'
import { Button } from '@/components/ui/button'
import { Field } from '@/features/auth/Field'
import { formatMoney, parseAmount } from './money'

type Props = Pick<ComponentProps<typeof Field>, 'label' | 'error' | 'hint' | 'action' | 'className' | 'placeholder'> & {
  currency: string
  value: string
  onChange: (value: string) => void
  /** The amount may be below zero. */
  signed?: boolean
}

const minus = /^\s*[-－]/

/** An amount as typed. The amount it is read as stands under it, so a misread shows before saving. */
export function MoneyField({ label, currency, value, onChange, signed, hint, action, ...props }: Props) {
  const { t, i18n } = useTranslation()
  const input = useRef<HTMLInputElement>(null)
  const amount_minor = parseAmount(value, currency)
  const read = amount_minor === null ? undefined : formatMoney({ amount_minor, currency }, i18n.language)

  // The decimal keypad of an iPhone has no minus key.
  function changeSign() {
    onChange(minus.test(value) ? value.replace(minus, '') : `-${value}`)
    input.current?.focus() // keeps the keypad open
  }

  return (
    <Field
      ref={input}
      label={label}
      inputMode="decimal"
      autoComplete="off"
      value={value}
      onChange={(e) => onChange(e.target.value)}
      hint={[read, hint].filter(Boolean).join(' · ')}
      action={
        signed ? (
          <Button variant="outline" size="icon" aria-label={`${t('accounts.changeSign')}: ${label}`} onClick={changeSign}>
            ±
          </Button>
        ) : (
          action
        )
      }
      {...props}
    />
  )
}
