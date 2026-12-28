/* oxlint-disable react/only-export-components -- a route table: it exports no component to refresh */
import { lazy, type ComponentType } from 'react'
import { createBrowserRouter } from 'react-router'
import { RequireAuth } from '@/features/auth/RequireAuth'
import { showLoading } from '@/lib/loading'
import EntriesPage from '@/pages/EntriesPage'
import HomePage from '@/pages/HomePage'
import LoginPage from '@/pages/LoginPage'
import NewEntryPage from '@/pages/NewEntryPage'
import NotFoundPage from '@/pages/NotFoundPage'
import App from './App'
import { PageError } from './PageError'

// The router keeps the old page until the new one is ready, so a <Suspense> fallback would not show.
const lazyPage = (load: () => Promise<{ default: ComponentType }>) => lazy(() => showLoading(load))

// Opened less often: each is downloaded on its first visit.
const AccountPage = lazyPage(() => import('@/pages/AccountPage'))
const AccountsPage = lazyPage(() => import('@/pages/AccountsPage'))
const BillsPage = lazyPage(() => import('@/pages/BillsPage'))
const BudgetsPage = lazyPage(() => import('@/pages/BudgetsPage'))
const CashFlowPage = lazyPage(() => import('@/pages/CashFlowPage'))
const CategoriesPage = lazyPage(() => import('@/pages/CategoriesPage'))
const EntryPage = lazyPage(() => import('@/pages/EntryPage'))
const ForecastPage = lazyPage(() => import('@/pages/ForecastPage'))
const ForgotPasswordPage = lazyPage(() => import('@/pages/ForgotPasswordPage'))
const LinkPersonPage = lazyPage(() => import('@/pages/LinkPersonPage'))
const NetWorthPage = lazyPage(() => import('@/pages/NetWorthPage'))
const NotificationsPage = lazyPage(() => import('@/pages/NotificationsPage'))
const PeoplePage = lazyPage(() => import('@/pages/PeoplePage'))
const PersonPage = lazyPage(() => import('@/pages/PersonPage'))
const PrivacyPage = lazyPage(() => import('@/pages/PrivacyPage'))
const RatesPage = lazyPage(() => import('@/pages/RatesPage'))
const ResetPasswordPage = lazyPage(() => import('@/pages/ResetPasswordPage'))
const SettingsPage = lazyPage(() => import('@/pages/SettingsPage'))
const SignupPage = lazyPage(() => import('@/pages/SignupPage'))
const SpendingPage = lazyPage(() => import('@/pages/SpendingPage'))
const SplitsPage = lazyPage(() => import('@/pages/SplitsPage'))
const VerifyEmailPage = lazyPage(() => import('@/pages/VerifyEmailPage'))

/** `handle`: the text that names the page in the title of the window. That goes to the history of the browser, so it never holds a name from the ledger. */
export const routes = [
  {
    element: <App />,
    children: [
      {
        index: true, handle: 'nav.home',
        element: (
          <RequireAuth>
            <HomePage />
          </RequireAuth>
        ),
      },
      { path: 'login', handle: 'auth.login', element: <LoginPage /> },
      { path: 'signup', handle: 'auth.signup', element: <SignupPage /> },
      { path: 'forgot-password', handle: 'auth.forgotPasswordTitle', element: <ForgotPasswordPage /> },
      { path: 'reset-password', handle: 'auth.resetPasswordTitle', element: <ResetPasswordPage /> },
      { path: 'verify-email', handle: 'auth.verifyEmailTitle', element: <VerifyEmailPage /> },
      { path: 'privacy', handle: 'privacy.title', element: <PrivacyPage /> },
      {
        path: 'notifications', handle: 'notifications.title',
        element: (
          <RequireAuth>
            <NotificationsPage />
          </RequireAuth>
        ),
      },
      {
        path: 'settings', handle: 'settings.title',
        element: (
          <RequireAuth>
            <SettingsPage />
          </RequireAuth>
        ),
      },
      {
        path: 'entries', handle: 'entry.list',
        element: (
          <RequireAuth>
            <EntriesPage />
          </RequireAuth>
        ),
      },
      {
        path: 'entries/:id', handle: 'entry.list',
        element: (
          <RequireAuth>
            <EntryPage />
          </RequireAuth>
        ),
      },
      {
        path: 'entries/new', handle: 'entry.title',
        element: (
          <RequireAuth>
            <NewEntryPage />
          </RequireAuth>
        ),
      },
      {
        path: 'accounts', handle: 'accounts.title',
        element: (
          <RequireAuth>
            <AccountsPage />
          </RequireAuth>
        ),
      },
      {
        path: 'accounts/:id', handle: 'accounts.title',
        element: (
          <RequireAuth>
            <AccountPage />
          </RequireAuth>
        ),
      },
      {
        path: 'people', handle: 'people.title',
        element: (
          <RequireAuth>
            <PeoplePage />
          </RequireAuth>
        ),
      },
      {
        path: 'people/link', handle: 'splits.linkPageTitle',
        element: (
          <RequireAuth>
            <LinkPersonPage />
          </RequireAuth>
        ),
      },
      {
        path: 'people/:id', handle: 'people.title',
        element: (
          <RequireAuth>
            <PersonPage />
          </RequireAuth>
        ),
      },
      {
        path: 'splits', handle: 'splits.title',
        element: (
          <RequireAuth>
            <SplitsPage />
          </RequireAuth>
        ),
      },
      {
        path: 'categories', handle: 'categoriesPage.title',
        element: (
          <RequireAuth>
            <CategoriesPage />
          </RequireAuth>
        ),
      },
      {
        path: 'rates', handle: 'rates.title',
        element: (
          <RequireAuth>
            <RatesPage />
          </RequireAuth>
        ),
      },
      {
        path: 'reports', handle: 'reports.cashFlow',
        element: (
          <RequireAuth>
            <CashFlowPage />
          </RequireAuth>
        ),
      },
      {
        path: 'bills', handle: 'bills.title',
        element: (
          <RequireAuth>
            <BillsPage />
          </RequireAuth>
        ),
      },
      {
        path: 'reports/budgets', handle: 'reports.budgets',
        element: (
          <RequireAuth>
            <BudgetsPage />
          </RequireAuth>
        ),
      },
      {
        path: 'reports/spending', handle: 'reports.spending',
        element: (
          <RequireAuth>
            <SpendingPage />
          </RequireAuth>
        ),
      },
      {
        path: 'reports/net-worth', handle: 'reports.netWorth',
        element: (
          <RequireAuth>
            <NetWorthPage />
          </RequireAuth>
        ),
      },
      {
        path: 'reports/forecast', handle: 'reports.forecast',
        element: (
          <RequireAuth>
            <ForecastPage />
          </RequireAuth>
        ),
      },
      { path: '*', handle: 'notFound.title', element: <NotFoundPage /> },
      // On each page, not on <App>: the header and menu stay when a page fails.
    ].map((route) => ({ ...route, errorElement: <PageError /> })),
  },
]

export const router = createBrowserRouter(routes)
