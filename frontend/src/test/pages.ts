// Loads every page before the tests start: a first import() inside a test can take longer than findBy waits.
import.meta.glob('@/pages/*Page.tsx', { eager: true })
