import { totalTokens } from "../core/json.ts"
import { localDay } from "../core/time.ts"
import type { RollupEntry, ToolId, UsageRecord } from "../core/types.ts"
import type { IndexCache } from "./cache.ts"

const bucketKey = (entry: { day: string; tool: ToolId; model: string }) => `${entry.day}\u0000${entry.tool}\u0000${entry.model}`

export class Rollup {
  private readonly seen = new Set<string>()
  private readonly buckets = new Map<string, RollupEntry>()
  private readonly latest: Partial<Record<ToolId, number>> = {}

  static from(snapshot: IndexCache): Rollup {
    const rollup = new Rollup()
    for (const key of snapshot.seen) rollup.seen.add(key)
    for (const entry of snapshot.entries) rollup.buckets.set(bucketKey(entry), { ...entry })
    Object.assign(rollup.latest, snapshot.lastActivity)
    return rollup
  }

  add(record: UsageRecord): boolean {
    if (totalTokens(record) === 0) return false
    if (record.dedupKey !== null) {
      if (this.seen.has(record.dedupKey)) return false
      this.seen.add(record.dedupKey)
    }
    const day = localDay(record.time)
    const key = bucketKey({ day, tool: record.tool, model: record.model })
    const bucket = this.buckets.get(key) ?? {
      day,
      tool: record.tool,
      model: record.model,
      input: 0,
      output: 0,
      cacheWrite: 0,
      cacheRead: 0,
      reasoning: 0,
    }
    bucket.input += record.input
    bucket.output += record.output
    bucket.cacheWrite += record.cacheWrite
    bucket.cacheRead += record.cacheRead
    bucket.reasoning += record.reasoning
    this.buckets.set(key, bucket)
    this.latest[record.tool] = Math.max(this.latest[record.tool] ?? 0, record.time)
    return true
  }

  entries(): RollupEntry[] {
    return [...this.buckets.values()]
      .map((entry) => ({ ...entry }))
      .sort((a, b) => a.day.localeCompare(b.day) || a.tool.localeCompare(b.tool) || a.model.localeCompare(b.model))
  }

  lastActivity(): Partial<Record<ToolId, number>> {
    return { ...this.latest }
  }

  snapshot(): Pick<IndexCache, "seen" | "entries" | "lastActivity"> {
    return { seen: [...this.seen], entries: this.entries(), lastActivity: this.lastActivity() }
  }
}
