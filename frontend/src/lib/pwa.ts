export async function registerServiceWorker(
  isProd = import.meta.env.PROD,
): Promise<ServiceWorkerRegistration | undefined> {
  if (!isProd || typeof navigator === 'undefined' || !('serviceWorker' in navigator)) {
    return undefined
  }
  try {
    return await navigator.serviceWorker.register('/sw.js')
  } catch {
    return undefined
  }
}
