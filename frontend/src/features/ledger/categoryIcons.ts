import {
  ArrowLeftRight, Banknote, Briefcase, Bus, CircleQuestionMark, Clapperboard, Coffee, GraduationCap, HeartPulse, House, Languages, Percent, ReceiptText, ShieldPlus, Shirt, ShoppingBasket, Smartphone, Tag, Utensils, Wallet,
  type LucideIcon,
} from 'lucide-react'
import type { components } from '@/lib/api/schema'
import { toDraft } from './eventForms'

const icons: Record<string, LucideIcon> = {
  rent: House, telecom: Smartphone, transport: Bus, education: GraduationCap, living: ShoppingBasket, food: Utensils, coffee: Coffee, household: ShoppingBasket, entertainment: Clapperboard,
  clothing: Shirt, health_insurance: ShieldPlus, medical: HeartPulse, fees_interest: Percent, uncategorised: CircleQuestionMark,
  salary: Banknote, part_time: Briefcase, translation: Languages, interpreting: Languages, scholarship: GraduationCap, other: Wallet,
}

/** The icon of a category; the user's own ones share one. */
export const iconOf = (key: string): LucideIcon => icons[key] ?? Tag

/** The icon of an entry: its category's, or one for what it is. */
export function iconOfEntry(entry: components['schemas']['EntryView']): LucideIcon {
  if (entry.status === 'to_confirm') return CircleQuestionMark
  const key = entry.event && toDraft(entry).category
  if (key) return iconOf(key)
  return entry.type === 'transfer' || entry.type === 'exchange' ? ArrowLeftRight : ReceiptText
}
