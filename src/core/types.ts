export type ToolId = "claude" | "codex" | "opencode" | "gemini" | "copilot"

export type TokenCounts = {
  input: number
  output: number
  cacheWrite: number
  cacheRead: number
  reasoning: number
}

export type UsageRecord = TokenCounts & {
  tool: ToolId
  model: string
  time: number
  dedupKey: string | null
}

export type LimitWindow = {
  id: string
  label: string
  usedPercent: number
  resetsAt: number | null
}

export type Limits = { plan: string | null; windows: LimitWindow[]; notes: string[] }

export type RollupEntry = TokenCounts & { day: string; tool: ToolId; model: string }
