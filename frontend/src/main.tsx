import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { RouterProvider } from 'react-router'
import './index.css'
import './i18n'
import { router } from './app/routes'
import { registerServiceWorker } from './lib/pwa'
import { ThemeProvider } from './theme/ThemeProvider'

void registerServiceWorker()

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <ThemeProvider>
      <RouterProvider router={router} />
    </ThemeProvider>
  </StrictMode>,
)
