import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { RouterProvider } from 'react-router'
import './index.css'
import { reloadOnce } from './app/reloadOnce'
import { router } from './app/routes'
import { startLocale } from './i18n'
import { registerServiceWorker } from './lib/pwa'
import { ThemeProvider } from './theme/ThemeProvider'

void registerServiceWorker()
window.addEventListener('vite:preloadError', () => reloadOnce())

const root = createRoot(document.getElementById('root')!)
void startLocale().then((loaded) =>
  root.render(
    loaded ? (
      <StrictMode>
        <ThemeProvider>
          <RouterProvider router={router} />
        </ThemeProvider>
      </StrictMode>
    ) : (
      // No language, so no words: the network is gone.
      <button type="button" className="p-4" onClick={() => window.location.reload()}>Cash Flow ↻</button>
    ),
  ),
)
