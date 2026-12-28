/** Placeholder rows while list data loads. Contains no text or interactive roles. */
export function ListSkeleton({ rows = 4 }: { rows?: number }) {
  return (
    <div aria-busy="true" className="flex animate-pulse flex-col gap-3 motion-reduce:animate-none">
      {Array.from({ length: rows }, (_, i) => (
        <div key={i} className="flex items-center gap-3 py-2">
          <div className="size-10 shrink-0 rounded-full bg-muted" />
          <div className="flex min-w-0 flex-1 flex-col gap-2">
            <div className="h-4 w-2/5 rounded bg-muted" />
            <div className="h-3 w-3/5 rounded bg-muted" />
          </div>
          <div className="h-4 w-16 shrink-0 rounded bg-muted" />
        </div>
      ))}
    </div>
  )
}

/** Placeholder layout while a detail page loads. Contains no text or interactive roles. */
export function DetailSkeleton() {
  return (
    <div aria-busy="true" className="flex animate-pulse flex-col gap-4 motion-reduce:animate-none">
      <div className="h-8 w-2/5 rounded-lg bg-muted" />
      <div className="h-4 w-3/5 rounded bg-muted" />
      <div className="h-12 rounded-lg bg-muted" />
      <div className="h-17 rounded-lg bg-muted" />
      <div className="h-17 rounded-lg bg-muted" />
      <div className="h-13 rounded-lg bg-muted" />
    </div>
  )
}

/** Placeholder layout while a report loads. Contains no text or interactive roles. */
export function ReportSkeleton() {
  return (
    <div aria-busy="true" className="flex animate-pulse flex-col gap-4 motion-reduce:animate-none">
      <div className="h-6 w-20 rounded bg-muted" />
      <div className="h-16 rounded-xl bg-muted" />
      <div className="flex flex-col gap-3">
        <div className="h-8 rounded bg-muted" />
        <div className="h-8 rounded bg-muted" />
        <div className="h-8 rounded bg-muted" />
        <div className="h-8 rounded bg-muted" />
      </div>
    </div>
  )
}
