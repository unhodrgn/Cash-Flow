import { useRef, useState, type ComponentType } from 'react'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'

type AddForm = ComponentType<{ onSaved: () => void }>
type Props = { title: string; add: string; Form: AddForm }

function AddCard({ Form, onSaved }: { Form: AddForm; onSaved: () => void }) {
  const card = useRef<HTMLDivElement>(null)
  // A save may end after its form was closed, and must not close the next one.
  const saved = () => {
    if (card.current) onSaved()
  }
  return (
    <Card ref={card} className="mx-auto w-full max-w-sm duration-250 ease-spring motion-safe:animate-in motion-safe:fade-in-0 motion-safe:slide-in-from-top-2">
      <CardContent>
        <Form onSaved={saved} />
      </CardContent>
    </Card>
  )
}

/** The title of a list, with a button that opens the form to add to it in place. */
export function ListHeader({ title, add, Form }: Props) {
  const [adding, setAdding] = useState(false)
  const addButton = useRef<HTMLButtonElement>(null)

  function close() {
    setAdding(false)
    addButton.current?.focus()
  }

  return (
    <>
      <div className="flex items-center justify-between gap-2">
        <h1 className="text-2xl font-bold tracking-tight">{title}</h1>
        <Button ref={addButton} variant="outline" size="sm" aria-expanded={adding} onClick={() => setAdding(!adding)}>
          {add}
        </Button>
      </div>
      {adding && <AddCard Form={Form} onSaved={close} />}
    </>
  )
}
