import { localDay } from "./time.ts"

export type Owner = { override: string | null; account: string }

type Period = "morning" | "afternoon" | "evening" | "night"

const weekdays = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"]

export const greetings: Record<Period, string[]> = {
  morning: ["good morning, {name}", "morning, {name}", "rise and shine, {name}", "coffee first, {name}?", "fresh start, {name}", "happy {weekday}, {name}"],
  afternoon: ["good afternoon, {name}", "afternoon, {name}", "hey there, {name}", "back at it, {name}?", "how's it going, {name}?", "happy {weekday}, {name}"],
  evening: ["good evening, {name}", "evening, {name}", "winding down, {name}?", "one more commit, {name}?", "golden hour, {name}", "happy {weekday}, {name}"],
  night: ["good night, {name}", "still up, {name}?", "burning the midnight oil, {name}?", "night owl hours, {name}", "quiet hours, {name}"],
}

export function periodOf(now: number): Period {
  const hour = new Date(now).getHours()
  if (hour >= 5 && hour < 12) return "morning"
  if (hour >= 12 && hour < 18) return "afternoon"
  if (hour >= 18 && hour < 23) return "evening"
  return "night"
}

function hash(text: string): number {
  let value = 2166136261
  for (const char of text) value = Math.imul(value ^ char.charCodeAt(0), 16777619)
  return value >>> 0
}

/** One phrase per period per day, so the greeting holds still until the time of day turns. */
export function greeting(now: number, name: string): string {
  const period = periodOf(now)
  const phrases = greetings[period]
  const phrase = phrases[hash(`${localDay(now)}:${period}`) % phrases.length] ?? "hello, {name}"
  return phrase.replace("{weekday}", weekdays[new Date(now).getDay()] ?? "").replace("{name}", name)
}

export function displayName(owner: Owner, githubLogin: string | null): string | null {
  const override = owner.override?.trim()
  return override || githubLogin || owner.account || null
}
