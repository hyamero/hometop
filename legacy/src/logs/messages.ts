import type { RollupEntry, ToolId } from "../core/types.ts"
import type { LogLimits } from "../providers/types.ts"

export type UsageSnapshot = {
  entries: RollupEntry[]
  lastActivity: Partial<Record<ToolId, number>>
  codexLimits: LogLimits | null
}

export type WorkerMessage =
  | { type: "progress"; done: number; total: number }
  | ({ type: "usage" } & UsageSnapshot)
  | { type: "error"; message: string }
