const minute = 60_000
const hour = 60 * minute
const day = 24 * hour
const weekdays = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
const months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]

const pad = (n: number) => String(n).padStart(2, "0")

export function localDay(ms: number): string {
  const date = new Date(ms)
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`
}

export function dayOffset(dayKey: string, days: number): string {
  const [year, month, date] = dayKey.split("-").map(Number)
  return localDay(new Date(year ?? 0, (month ?? 1) - 1, (date ?? 1) + days).getTime())
}

export function formatReset(now: number, resetsAt: number | null): string {
  if (resetsAt === null) return ""
  const left = resetsAt - now
  if (left <= 0) return "now"
  if (left < hour) return `${Math.floor(left / minute)}m`
  if (left < day) return `${Math.floor(left / hour)}h${pad(Math.floor((left % hour) / minute))}m`
  const date = new Date(resetsAt)
  if (left < 7 * day) return weekdays[date.getDay()] ?? ""
  return `${date.getDate()} ${months[date.getMonth()]}`
}


export function weekdayName(ms: number): string {
  return weekdays[new Date(ms).getDay()] ?? ""
}

export function monthName(ms: number): string {
  return months[new Date(ms).getMonth()] ?? ""
}

export function formatDay(dayKey: string): string {
  const [year, month, date] = dayKey.split("-").map(Number)
  return `${date} ${months[(month ?? 1) - 1]} ${year}`
}
