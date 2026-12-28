import { useState } from 'react'
import { Button } from '@/components/ui/button'

type Props = {
  label: string
  ariaLabel?: string
  prompt: string
  confirmLabel?: string
  cancelLabel: string
  busy?: boolean
  variant?: 'destructive' | 'outline' | 'ghost'
  size?: 'default' | 'sm' | 'lg'
  className?: string
  onConfirm: () => void
}

type BoxProps = {
  prompt: string
  confirmLabel: string
  cancelLabel: string
  busy?: boolean
  size?: 'default' | 'sm' | 'lg'
  onConfirm: () => void
  onCancel: () => void
}

/** Inline delete confirmation box shared by toggle and externally controlled triggers. */
export function ConfirmDeleteBox({
  prompt,
  confirmLabel,
  cancelLabel,
  busy = false,
  size = 'default',
  onConfirm,
  onCancel,
}: BoxProps) {
  const actionSize = size === 'sm' ? 'sm' : 'default'

  return (
    <div className="flex flex-col gap-2 rounded-xl border border-destructive/30 bg-negative-soft p-3">
      <p className="text-sm text-destructive">{prompt}</p>
      <div className="flex flex-wrap gap-2">
        <Button type="button" variant="destructive" size={actionSize} disabled={busy} onClick={onConfirm}>
          {confirmLabel}
        </Button>
        <Button type="button" variant="outline" size={actionSize} disabled={busy} onClick={onCancel}>
          {cancelLabel}
        </Button>
      </div>
    </div>
  )
}

/** Inline delete confirmation that replaces native `window.confirm()`. */
export function ConfirmDelete({
  label,
  ariaLabel,
  prompt,
  confirmLabel = label,
  cancelLabel,
  busy = false,
  variant = 'outline',
  size = 'default',
  className,
  onConfirm,
}: Props) {
  const [confirming, setConfirming] = useState(false)

  if (!confirming) {
    return (
      <Button
        type="button"
        variant={variant}
        size={size}
        disabled={busy}
        aria-label={ariaLabel}
        className={className}
        onClick={() => setConfirming(true)}
      >
        {label}
      </Button>
    )
  }

  return (
    <ConfirmDeleteBox
      prompt={prompt}
      confirmLabel={confirmLabel}
      cancelLabel={cancelLabel}
      busy={busy}
      size={size}
      onConfirm={() => {
        setConfirming(false)
        onConfirm()
      }}
      onCancel={() => setConfirming(false)}
    />
  )
}
