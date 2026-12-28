import { useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate } from 'react-router'
import { Button } from '@/components/ui/button'
import { Field } from '@/features/auth/Field'
import { PasswordField } from '@/features/auth/PasswordField'
import { api } from '@/lib/api/client'
import { errorFields, errorKey } from '@/lib/api/errors'
import type { components } from '@/lib/api/schema'

type Me = components['schemas']['Me']

export function DeleteAccountSection({ me }: { me: Me }) {
  const { t } = useTranslation()
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const [open, setOpen] = useState(false)
  const [password, setPassword] = useState('')
  const [confirm, setConfirm] = useState('')
  const [error, setError] = useState<string>()
  const [fields, setFields] = useState<Record<string, string>>({})
  const [busy, setBusy] = useState(false)

  function cancel() {
    setOpen(false)
    setPassword('')
    setConfirm('')
    setError(undefined)
    setFields({})
  }

  async function submit(e: React.SyntheticEvent) {
    e.preventDefault()
    setBusy(true)
    setError(undefined)
    setFields({})
    try {
      const { response, error } = await api.DELETE('/api/v1/me', {
        body: me.has_password ? { password } : { confirm: confirm.trim() },
      })
      if (response.ok) {
        queryClient.clear()
        queryClient.setQueryData(['me'], null)
        void navigate('/login', { replace: true })
      } else {
        setError(errorKey(error))
        setFields(errorFields(error))
      }
    } catch {
      setError('errors.unknown')
    } finally {
      setBusy(false)
    }
  }

  return (
    <section className="flex flex-col gap-3 border-t pt-6">
      <h2 className="font-medium text-destructive">{t('settings.deleteAccount')}</h2>
      <p className="text-sm text-muted-foreground">{t('settings.deleteWarning')}</p>
      {!open ? (
        <Button type="button" variant="destructive" onClick={() => setOpen(true)}>
          {t('settings.deleteAccount')}
        </Button>
      ) : (
        <form onSubmit={submit} className="flex flex-col gap-3">
          {me.has_password ? (
            <PasswordField
              label={t('auth.password')}
              autoComplete="current-password"
              required
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              error={fields.password}
            />
          ) : (
            <Field
              label={t('settings.deleteConfirmLabel')}
              autoComplete="off"
              required
              value={confirm}
              onChange={(e) => setConfirm(e.target.value)}
              error={fields.confirm}
            />
          )}
          {error && <p role="alert" className="text-sm text-destructive">{t(error)}</p>}
          <div className="flex flex-wrap gap-2">
            <Button
              type="submit"
              variant="destructive"
              disabled={busy || (!me.has_password && confirm.trim() !== 'DELETE')}
            >
              {t('settings.deleteConfirmButton')}
            </Button>
            <Button type="button" variant="outline" disabled={busy} onClick={cancel}>
              {t('settings.cancel')}
            </Button>
          </div>
        </form>
      )}
    </section>
  )
}
