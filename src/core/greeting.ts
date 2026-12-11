import { localDay } from "./time.ts"

export type Owner = { override: string | null; account: string }

type Period = "early" | "morning" | "afternoon" | "evening" | "late"

const weekdays = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"]
const daysWorthNaming = new Set([0, 5, 6])

export const greetings: Record<Period, string[]> = {
  early: ["good morning, {name}", "early start, {name}"],
  morning: ["good morning, {name}", "morning, {name}"],
  afternoon: ["good afternoon, {name}", "afternoon, {name}", "hey, {name}"],
  evening: ["good evening, {name}", "evening, {name}"],
  late: ["still up, {name}?", "working late, {name}?"],
}

export function periodOf(now: number): Period {
  const hour = new Date(now).getHours()
  if (hour >= 5 && hour < 8) return "early"
  if (hour >= 8 && hour < 12) return "morning"
  if (hour >= 12 && hour < 18) return "afternoon"
  if (hour >= 18 && hour < 23) return "evening"
  return "late"
}

export function phrasesFor(now: number): string[] {
  const period = periodOf(now)
  const day = new Date(now).getDay()
  const named = period !== "late" && daysWorthNaming.has(day) ? [`happy ${weekdays[day]}, {name}`] : []
  return [...greetings[period], ...named]
}

function hash(text: string): number {
  let value = 2166136261
  for (const char of text) value = Math.imul(value ^ char.charCodeAt(0), 16777619)
  return value >>> 0
}

/** One phrase per period per day, so the greeting holds still until the time of day turns. */
export function greeting(now: number, name: string): string {
  const phrases = phrasesFor(now)
  const phrase = phrases[hash(`${localDay(now)}:${periodOf(now)}`) % phrases.length] ?? "hello, {name}"
  return phrase.replace("{name}", name)
}

export function displayName(owner: Owner, githubLogin: string | null): string | null {
  const override = owner.override?.trim()
  return override || githubLogin || owner.account || null
}
