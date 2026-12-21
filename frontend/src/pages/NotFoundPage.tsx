import { useTranslation } from 'react-i18next'

export default function NotFoundPage() {
  const { t } = useTranslation()
  return <h1 className="text-xl font-semibold">{t('notFound.title')}</h1>
}
