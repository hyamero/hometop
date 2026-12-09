const tokenUnits = [
  { size: 1e9, suffix: "B" },
  { size: 1e6, suffix: "M" },
  { size: 1e3, suffix: "K" },
]

export function compactTokens(n: number): string {
  const unit = tokenUnits.find((candidate) => n >= candidate.size)
  return unit ? `${(n / unit.size).toFixed(1)}${unit.suffix}` : String(Math.round(n))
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
