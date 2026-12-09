export type Json = Record<string, unknown>

export function asObject(value: unknown): Json | null {
  return typeof value === "object" && value !== null && !Array.isArray(value) ? (value as Json) : null
}

export function asNumber(value: unknown): number {
  return typeof value === "number" && Number.isFinite(value) ? value : 0
}

export function asString(value: unknown): string | null {
  return typeof value === "string" ? value : null
}

export function asArray(value: unknown): unknown[] {
  return Array.isArray(value) ? value : []
}

export function parseJsonObject(text: string): Json | null {
  try {
    return asObject(JSON.parse(text))
  } catch {
    return null
  }
}

export function totalTokens(counts: { input: number; output: number; cacheWrite: number; cacheRead: number }): number {
  return counts.input + counts.output + counts.cacheWrite + counts.cacheRead
}
