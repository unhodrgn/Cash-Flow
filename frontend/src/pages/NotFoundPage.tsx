import { useTranslation } from 'react-i18next'

export default function NotFoundPage() {
  const { t } = useTranslation()
  return <h1 className="text-2xl font-bold tracking-tight">{t('notFound.title')}</h1>
}
