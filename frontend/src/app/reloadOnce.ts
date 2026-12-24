const STORAGE_KEY = 'cashflow.reloadedFrom'

/** After a deploy, an open tab asks for page files that are gone: get the new version. */
export function reloadOnce(reload = () => window.location.reload()) {
  if (!navigator.onLine) return // the browser's offline page would replace the app
  const build = import.meta.url // hashed file name: changes when any page changes
  try {
    if (sessionStorage.getItem(STORAGE_KEY) === build) return
    sessionStorage.setItem(STORAGE_KEY, build)
  } catch {
    return // without the mark it could reload forever
  }
  reload()
}
