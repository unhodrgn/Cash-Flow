import type { ReactNode } from 'react'

/** What a form tells: an error, or that it is done. */
export function Notes({ message, notice }: { message?: string; notice?: ReactNode }) {
  return (
    <>
      {message && <p role="alert" className="text-sm text-destructive">{message}</p>}
      {notice && <p role="status" className="text-sm">{notice}</p>}
    </>
  )
}
