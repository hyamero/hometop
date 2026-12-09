const tokenUnits = [
  { size: 1e9, suffix: "B" },
  { size: 1e6, suffix: "M" },
  { size: 1e3, suffix: "K" },
]

export function compactTokens(n: number): string {
  const unit = tokenUnits.find((candidate) => n >= candidate.size)
  if (!unit) return String(Math.round(n))
  const value = n / unit.size
  return `${value.toFixed(value >= 100 ? 0 : 1)}${unit.suffix}`
}

function dollars(usd: number): string {
  if (usd >= 1000) return `$${(usd / 1000).toFixed(1)}K`
  if (usd >= 100) return `$${Math.round(usd)}`
  return `$${usd.toFixed(2)}`
}

export function money(usd: number, unpriced: boolean): string {
  if (!unpriced) return dollars(usd)
  return usd > 0 ? `${dollars(usd)}+?` : "$?"
}

export type Tone = "ok" | "warn" | "danger"

export function meterTone(usedPercent: number): Tone {
  if (usedPercent > 90) return "danger"
  if (usedPercent >= 70) return "warn"
  return "ok"
}

const byteUnits = ["B", "K", "M", "G", "T"]

export function compactBytes(bytes: number): string {
  let value = Math.max(0, bytes)
  let unit = 0
  while (value >= 1024 && unit < byteUnits.length - 1) {
    value /= 1024
    unit++
  }
  const digits = unit > 0 && value < 10 ? 1 : 0
  return `${value.toFixed(digits)}${byteUnits[unit]}`
}

export function ageText(ms: number): string {
  const minutes = Math.floor(ms / 60_000)
  if (minutes < 1) return "just now"
  if (minutes < 60) return `${minutes}m ago`
  const hours = Math.floor(minutes / 60)
  if (hours < 48) return `${hours}h ago`
  return `${Math.floor(hours / 24)}d ago`
}

export function uptimeText(seconds: number): string {
  const minutes = Math.floor(seconds / 60)
  const hours = Math.floor(minutes / 60)
  const days = Math.floor(hours / 24)
  if (days > 0) return `${days}d ${hours % 24}h`
  if (hours > 0) return `${hours}h ${minutes % 60}m`
  return `${minutes}m`
}
