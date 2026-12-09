import { type Summary, type SummaryFilter, summarize } from "../core/cost.ts"
import type { RollupEntry, ToolId } from "../core/types.ts"

const byEntries = new WeakMap<readonly RollupEntry[], Map<string, Summary>>()

/** Usage only changes when the worker sends new entries, but the dashboard redraws on every sample, key and mouse move. */
export function summaryOf(entries: readonly RollupEntry[], filter: SummaryFilter): Summary {
  let cached = byEntries.get(entries)
  if (!cached) {
    cached = new Map()
    byEntries.set(entries, cached)
  }
  const key = `${filter.tool ?? ""}|${filter.model ?? ""}|${filter.from}|${filter.to}`
  let summary = cached.get(key)
  if (!summary) {
    summary = summarize(entries as RollupEntry[], filter)
    cached.set(key, summary)
  }
  return summary
}

export function summaryAcross(entries: readonly RollupEntry[], tools: readonly ToolId[], from: string, to: string): Summary {
  const total: Summary = { input: 0, output: 0, cacheWrite: 0, cacheRead: 0, reasoning: 0, tokens: 0, cost: 0, unpriced: false }
  for (const tool of tools) {
    const part = summaryOf(entries, { tool, from, to })
    total.input += part.input
    total.output += part.output
    total.cacheWrite += part.cacheWrite
    total.cacheRead += part.cacheRead
    total.reasoning += part.reasoning
    total.tokens += part.tokens
    total.cost += part.cost
    total.unpriced ||= part.unpriced
  }
  return total
}
