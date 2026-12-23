import { createBrowserRouter } from 'react-router'
import { RequireAuth } from '@/features/auth/RequireAuth'
import AccountPage from '@/pages/AccountPage'
import AccountsPage from '@/pages/AccountsPage'
import CashFlowPage from '@/pages/CashFlowPage'
import CategoriesPage from '@/pages/CategoriesPage'
import EntriesPage from '@/pages/EntriesPage'
import EntryPage from '@/pages/EntryPage'
import HomePage from '@/pages/HomePage'
import LoginPage from '@/pages/LoginPage'
import NetWorthPage from '@/pages/NetWorthPage'
import NewEntryPage from '@/pages/NewEntryPage'
import NotFoundPage from '@/pages/NotFoundPage'
import PeoplePage from '@/pages/PeoplePage'
import PersonPage from '@/pages/PersonPage'
import PrivacyPage from '@/pages/PrivacyPage'
import RatesPage from '@/pages/RatesPage'
import SettingsPage from '@/pages/SettingsPage'
import SignupPage from '@/pages/SignupPage'
import SpendingPage from '@/pages/SpendingPage'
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
      { path: 'privacy', element: <PrivacyPage /> },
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
        path: 'people/:id',
        element: (
          <RequireAuth>
            <PersonPage />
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
      { path: '*', element: <NotFoundPage /> },
    ],
  },
]

export const router = createBrowserRouter(routes)
