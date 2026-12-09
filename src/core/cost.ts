import { totalTokens } from "./json.ts"
import type { Price } from "./price.ts"
import type { RollupEntry, TokenCounts, ToolId } from "./types.ts"
import { prices } from "../prices.ts"

function candidates(model: string): string[] {
  const unprefixed = model.replace(/^[^/]+\//, "")
  const undated = unprefixed.replace(/@.*$/, "").replace(/-\d{8}$/, "")
  return [model, unprefixed, undated]
}

export function priceFor(model: string): Price | null {
  for (const name of candidates(model)) {
    const price = prices[name]
    if (price) return price
  }
  return null
}

export type Summary = TokenCounts & { tokens: number; cost: number; unpriced: boolean }

export type SummaryFilter = { tool?: ToolId; from: string; to: string; model?: string }

export function summarize(entries: RollupEntry[], filter: SummaryFilter): Summary {
  const summary: Summary = { input: 0, output: 0, cacheWrite: 0, cacheRead: 0, reasoning: 0, tokens: 0, cost: 0, unpriced: false }
  for (const entry of entries) {
    if (entry.day < filter.from || entry.day > filter.to) continue
    if (filter.tool && entry.tool !== filter.tool) continue
    if (filter.model && entry.model !== filter.model) continue
    summary.input += entry.input
    summary.output += entry.output
    summary.cacheWrite += entry.cacheWrite
    summary.cacheRead += entry.cacheRead
    summary.reasoning += entry.reasoning
    const price = priceFor(entry.model)
    if (price) {
      summary.cost +=
        entry.input * price.input + entry.output * price.output + entry.cacheWrite * price.cacheWrite + entry.cacheRead * price.cacheRead
    } else if (totalTokens(entry) > 0) {
      summary.unpriced = true
    }
  }
  summary.tokens = totalTokens(summary)
  return summary
}
