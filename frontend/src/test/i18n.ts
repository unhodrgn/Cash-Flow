// Every language is loaded before a test starts, so a test can switch and read texts at once.
import i18n from '@/i18n'

for (const [path, texts] of Object.entries(import.meta.glob('@/i18n/locales/*.json', { eager: true, import: 'default' })))
  i18n.addResourceBundle(path.slice(-7, -5), 'translation', texts)
// The service worker's test runs without a document.
if (typeof document !== 'undefined') await i18n.changeLanguage('en')
