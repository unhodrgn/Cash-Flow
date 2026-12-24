import { useSyncExternalStore } from 'react'

let running = 0
const listeners = new Set<() => void>()

function count(change: number) {
  running += change
  listeners.forEach((listener) => listener())
}

function subscribe(listener: () => void) {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

/** Runs a download of app code or texts; <LoadingBar> shows until it ends. */
export async function showLoading<T>(download: () => Promise<T>): Promise<T> {
  await null // React starts a lazy page while it renders, and no state may change then
  count(1)
  try {
    return await download()
  } finally {
    count(-1)
  }
}

export const useIsLoading = () => useSyncExternalStore(subscribe, () => running > 0)
