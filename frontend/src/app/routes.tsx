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

export const routes = [
  {
    element: <App />,
    children: [
      {
        index: true,
        element: (
          <RequireAuth>
            <HomePage />
          </RequireAuth>
        ),
      },
      { path: 'login', element: <LoginPage /> },
      { path: 'signup', element: <SignupPage /> },
      { path: 'forgot-password', element: <ForgotPasswordPage /> },
      { path: 'reset-password', element: <ResetPasswordPage /> },
      { path: 'verify-email', element: <VerifyEmailPage /> },
      { path: 'privacy', element: <PrivacyPage /> },
      {
        path: 'notifications',
        element: (
          <RequireAuth>
            <NotificationsPage />
          </RequireAuth>
        ),
      },
      {
        path: 'settings',
        element: (
          <RequireAuth>
            <SettingsPage />
          </RequireAuth>
        ),
      },
      {
        path: 'entries',
        element: (
          <RequireAuth>
            <EntriesPage />
          </RequireAuth>
        ),
      },
      {
        path: 'entries/:id',
        element: (
          <RequireAuth>
            <EntryPage />
          </RequireAuth>
        ),
      },
      {
        path: 'entries/new',
        element: (
          <RequireAuth>
            <NewEntryPage />
          </RequireAuth>
        ),
      },
      {
        path: 'accounts',
        element: (
          <RequireAuth>
            <AccountsPage />
          </RequireAuth>
        ),
      },
      {
        path: 'accounts/:id',
        element: (
          <RequireAuth>
            <AccountPage />
          </RequireAuth>
        ),
      },
      {
        path: 'people',
        element: (
          <RequireAuth>
            <PeoplePage />
          </RequireAuth>
        ),
      },
      {
        path: 'people/link',
        element: (
          <RequireAuth>
            <LinkPersonPage />
          </RequireAuth>
        ),
      },
      {
        path: 'people/:id',
        element: (
          <RequireAuth>
            <PersonPage />
          </RequireAuth>
        ),
      },
      {
        path: 'splits',
        element: (
          <RequireAuth>
            <SplitsPage />
          </RequireAuth>
        ),
      },
      {
        path: 'categories',
        element: (
          <RequireAuth>
            <CategoriesPage />
          </RequireAuth>
        ),
      },
      {
        path: 'rates',
        element: (
          <RequireAuth>
            <RatesPage />
          </RequireAuth>
        ),
      },
      {
        path: 'reports',
        element: (
          <RequireAuth>
            <CashFlowPage />
          </RequireAuth>
        ),
      },
      {
        path: 'bills',
        element: (
          <RequireAuth>
            <BillsPage />
          </RequireAuth>
        ),
      },
      {
        path: 'reports/budgets',
        element: (
          <RequireAuth>
            <BudgetsPage />
          </RequireAuth>
        ),
      },
      {
        path: 'reports/spending',
        element: (
          <RequireAuth>
            <SpendingPage />
          </RequireAuth>
        ),
      },
      {
        path: 'reports/net-worth',
        element: (
          <RequireAuth>
            <NetWorthPage />
          </RequireAuth>
        ),
      },
      {
        path: 'reports/forecast',
        element: (
          <RequireAuth>
            <ForecastPage />
          </RequireAuth>
        ),
      },
      { path: '*', element: <NotFoundPage /> },
      // On each page, not on <App>: the header and menu stay when a page fails.
    ].map((route) => ({ ...route, errorElement: <PageError /> })),
  },
]

export const router = createBrowserRouter(routes)
