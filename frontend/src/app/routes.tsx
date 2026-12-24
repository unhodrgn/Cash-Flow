import { createBrowserRouter } from 'react-router'
import { RequireAuth } from '@/features/auth/RequireAuth'
import AccountPage from '@/pages/AccountPage'
import AccountsPage from '@/pages/AccountsPage'
import BillsPage from '@/pages/BillsPage'
import BudgetsPage from '@/pages/BudgetsPage'
import CashFlowPage from '@/pages/CashFlowPage'
import CategoriesPage from '@/pages/CategoriesPage'
import EntriesPage from '@/pages/EntriesPage'
import EntryPage from '@/pages/EntryPage'
import ForecastPage from '@/pages/ForecastPage'
import ForgotPasswordPage from '@/pages/ForgotPasswordPage'
import HomePage from '@/pages/HomePage'
import LinkPersonPage from '@/pages/LinkPersonPage'
import LoginPage from '@/pages/LoginPage'
import NetWorthPage from '@/pages/NetWorthPage'
import NewEntryPage from '@/pages/NewEntryPage'
import NotFoundPage from '@/pages/NotFoundPage'
import NotificationsPage from '@/pages/NotificationsPage'
import PeoplePage from '@/pages/PeoplePage'
import PersonPage from '@/pages/PersonPage'
import PrivacyPage from '@/pages/PrivacyPage'
import RatesPage from '@/pages/RatesPage'
import ResetPasswordPage from '@/pages/ResetPasswordPage'
import SettingsPage from '@/pages/SettingsPage'
import SignupPage from '@/pages/SignupPage'
import SpendingPage from '@/pages/SpendingPage'
import SplitsPage from '@/pages/SplitsPage'
import VerifyEmailPage from '@/pages/VerifyEmailPage'
import App from './App'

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
    ],
  },
]

export const router = createBrowserRouter(routes)
