import { useEffect, useRef, useState, type RefObject } from 'react'
import { useTranslation } from 'react-i18next'
import { BackLink } from '@/components/ui/back-link'
import { Button } from '@/components/ui/button'
import { ListSkeleton } from '@/components/ui/skeleton'
import { ArchiveButton } from '@/features/ledger/ArchiveButton'
import { CategoryForm } from '@/features/ledger/CategoryForm'
import { ListHeader } from '@/features/ledger/ListHeader'
import { NameForm } from '@/features/ledger/NameForm'
import { categoryName, ownCategoryName } from '@/features/ledger/names'
import { useCategories, usePatchCategory, type Patch } from '@/features/ledger/useLedger'
import { categoryKinds, systemCategories } from '@/i18n/options'
import type { components } from '@/lib/api/schema'

type Category = components['schemas']['Category']
/** The category this page is archiving or unarchiving, as it was before. */
type Moving = RefObject<Category | null>

function useMove(category: Category, movingRef: Moving): Patch {
  const patch: Patch = usePatchCategory(category.key)
  return async (body) => {
    movingRef.current = category
    const result = await patch(body)
    // Refused, so it stays. After a 5xx it may still have moved.
    if (result.error && result.response && result.response.status < 500 && movingRef.current === category) movingRef.current = null
    return result
  }
}

function CategoryRow({ category, editing, onEdit, movingRef }: { category: Category; editing: boolean; onEdit: () => void; movingRef: Moving }) {
  const { t } = useTranslation()
  const patch = usePatchCategory(category.key)
  const move = useMove(category, movingRef)
  const name = ownCategoryName(t, category)
  return (
    <>
      <div className="flex min-h-12 items-center justify-between gap-3 py-2">
        <span className="min-w-0 wrap-anywhere">{name}</span>
        {!systemCategories.includes(category.key) && (
          <Button variant="outline" size="sm" aria-label={`${t('categoriesPage.edit')}: ${name}`} aria-expanded={editing} onClick={onEdit}>
            {t('categoriesPage.edit')}
          </Button>
        )}
      </div>
      {editing && (
        <div className="flex flex-col gap-4 pb-4">
          <NameForm name={name} patch={patch} hint={category.name == null ? t('categoriesPage.renameHint') : undefined} />
          <ArchiveButton archived={false} patch={move} />
        </div>
      )}
    </>
  )
}

function ArchivedRow({ category, name, movingRef }: { category: Category; name: string; movingRef: Moving }) {
  const { t } = useTranslation()
  const move = useMove(category, movingRef)
  const kind = t(`categoriesPage.${category.kind}`)
  return (
    <li className="flex flex-wrap items-center justify-between gap-3 py-2">
      <span className="flex min-w-0 flex-col">
        <span className="wrap-anywhere">{name}</span>
        <span className="text-sm text-muted-foreground">{kind}</span>
      </span>
      <ArchiveButton archived patch={move} name={`${name}, ${kind}`} />
    </li>
  )
}

type SectionProps = { kind: string; open: Category[]; editing?: string; setEditing: (key?: string) => void; movingRef: Moving }

/** The open categories of one kind, children under their parent. */
function Section({ kind, open, editing, setEditing, movingRef }: SectionProps) {
  const { t } = useTranslation()
  const heading = useRef<HTMLHeadingElement>(null)
  // A row that this page archives or brings back takes the focused button away with it.
  useEffect(() => {
    const before = movingRef.current
    if (before?.kind !== kind || open.some((c) => c.key === before.key) !== before.archived) return
    movingRef.current = null
    if (document.activeElement === document.body) heading.current?.focus({ preventScroll: true })
  }, [kind, open, movingRef])

  const row = (c: Category) => (
    <CategoryRow category={c} editing={editing === c.key} onEdit={() => setEditing(editing === c.key ? undefined : c.key)} movingRef={movingRef} />
  )

  return (
    <section>
      <h2 ref={heading} tabIndex={-1} className="text-lg font-semibold">{t(`categoriesPage.${kind}`)}</h2>
      <ul className="divide-y">
        {open.filter((c) => !c.parent_key).map((c) => {
          const children = open.filter((child) => child.parent_key === c.key)
          return (
            <li key={c.key}>
              {row(c)}
              {children.length > 0 && (
                <ul className="divide-y border-t pl-6">
                  {children.map((child) => <li key={child.key}>{row(child)}</li>)}
                </ul>
              )}
            </li>
          )
        })}
      </ul>
    </section>
  )
}

export default function CategoriesPage() {
  const { t } = useTranslation()
  const { data: categories, isPending, isError } = useCategories()
  const [editing, setEditing] = useState<string>()
  const movingRef = useRef<Category>(null)
  const archived = categories?.filter((c) => c.archived) ?? []
  // So the row is closed when it comes back.
  if (archived.some((c) => c.key === editing)) setEditing(undefined)

  return (
    <div className="flex flex-col gap-6">
      <BackLink to="/settings" />
      <ListHeader title={t('categoriesPage.title')} add={t('categoriesPage.add')} Form={CategoryForm} />
      {isError && <p role="alert" className="text-sm text-destructive">{t(categories ? 'errors.stale' : 'errors.unknown')}</p>}
      {isPending && !categories && <ListSkeleton rows={4} />}
      {categories &&
        categoryKinds.map((kind) => (
          <Section key={kind} kind={kind} open={categories.filter((c) => c.kind === kind && !c.archived)} editing={editing} setEditing={setEditing} movingRef={movingRef} />
        ))}
      {categories && archived.length > 0 && (
        <details>
          <summary className="font-medium">{t('accounts.archived')}</summary>
          <ul className="divide-y">
            {archived.map((c) => <ArchivedRow key={c.key} category={c} name={categoryName(t, categories, c)} movingRef={movingRef} />)}
          </ul>
        </details>
      )}
    </div>
  )
}
