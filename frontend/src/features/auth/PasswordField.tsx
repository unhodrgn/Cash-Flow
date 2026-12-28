import { Eye, EyeOff } from 'lucide-react'
import { useState, type ComponentProps } from 'react'
import { useTranslation } from 'react-i18next'
import { Button } from '@/components/ui/button'
import { Field } from './Field'

/** A password, with a button that shows what was typed. */
export function PasswordField(props: Omit<ComponentProps<typeof Field>, 'type' | 'action' | 'className'>) {
  const { t } = useTranslation()
  const [shown, setShown] = useState(false)
  const Icon = shown ? EyeOff : Eye
  return (
    <Field
      {...props}
      type={shown ? 'text' : 'password'}
      // While shown it is a text input: no keyboard may change it, nor a spell checker send it away.
      autoCapitalize="none"
      autoCorrect="off"
      spellCheck={false}
      // Edge draws a button of its own.
      className="pr-12 [&::-ms-reveal]:hidden"
      action={
        // Over the end of the input.
        <Button variant="ghost" size="icon" aria-label={t('auth.showPassword')} aria-pressed={shown} onClick={() => setShown(!shown)} className="z-1 -ml-13 desk:-ml-10">
          <Icon aria-hidden className="size-5" />
        </Button>
      }
    />
  )
}
