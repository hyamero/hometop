import { join } from "node:path"
import { asArray, asNumber, asObject, asString, parseJsonObject, totalTokens, type Json } from "../core/json.ts"
import { firstJsonReply } from "../core/lines.ts"
import { type Env, exists, which } from "../core/paths.ts"
import type { LimitWindow, Limits, UsageRecord } from "../core/types.ts"
import type { FileState, Provider } from "./types.ts"

const probeArgs = [
  "--print",
  "--input-format", "stream-json",
  "--output-format", "stream-json",
  "--verbose",
  "--no-session-persistence",
  "--tools", "",
  "--strict-mcp-config",
  "--mcp-config", '{"mcpServers":{}}',
  "--setting-sources", "",
  "--settings", '{"disableAllHooks":true}',
]

const probeRequests = [
  { type: "control_request", request_id: "i", request: { subtype: "initialize" } },
  { type: "control_request", request_id: "u", request: { subtype: "get_usage", skip_behaviors: true } },
]

const fixedWindows = [
  { key: "five_hour", id: "5h", label: "5h" },
  { key: "seven_day", id: "week", label: "week" },
  { key: "seven_day_opus", id: "week-opus", label: "week Opus" },
  { key: "seven_day_sonnet", id: "week-sonnet", label: "week Sonnet" },
]

function toWindow(id: string, label: string, raw: Json): LimitWindow {
  const precise = raw.utilization_precise
  const resetsAt = asString(raw.resets_at)
  return {
    id,
    label,
    usedPercent: typeof precise === "number" ? precise : asNumber(raw.utilization),
    resetsAt: resetsAt ? Date.parse(resetsAt) : null,
  }
}

function extraUsageNote(raw: Json | null): string | null {
  if (!raw || raw.is_enabled !== true) return null
  const scale = 10 ** asNumber(raw.decimal_places)
  const places = asNumber(raw.decimal_places)
  const used = (asNumber(raw.used_credits) / scale).toFixed(places)
  const limit = (asNumber(raw.monthly_limit) / scale).toFixed(places)
  return `extra usage ${used}/${limit} ${asString(raw.currency) ?? ""}`.trim()
}

export function parseClaudeUsage(response: unknown): Limits {
  const body = asObject(response)
  const rateLimits = asObject(body?.rate_limits)
  if (!body || body.rate_limits_available !== true || !rateLimits) {
    throw new Error("claude rate limits unavailable")
  }
  const windows: LimitWindow[] = []
  for (const { key, id, label } of fixedWindows) {
    const raw = asObject(rateLimits[key])
    if (raw) windows.push(toWindow(id, label, raw))
  }
  for (const scoped of asArray(rateLimits.model_scoped)) {
    const raw = asObject(scoped)
    const name = asString(raw?.display_name)
    if (raw && name) windows.push(toWindow(`week-${name.toLowerCase()}`, `week ${name}`, raw))
  }
  const note = extraUsageNote(asObject(rateLimits.extra_usage))
  return { plan: asString(body.subscription_type), windows, notes: note ? [note] : [] }
}

export function parseClaudeLine(line: string, _file: FileState): UsageRecord | null {
  const entry = parseJsonObject(line)
  if (!entry || entry.type !== "assistant") return null
  const message = asObject(entry.message)
  const usage = asObject(message?.usage)
  const timestamp = asString(entry.timestamp)
  if (!message || !usage || !timestamp) return null
  const counts = {
    input: asNumber(usage.input_tokens),
    output: asNumber(usage.output_tokens),
    cacheWrite: asNumber(usage.cache_creation_input_tokens),
    cacheRead: asNumber(usage.cache_read_input_tokens),
    reasoning: asNumber(asObject(usage.output_tokens_details)?.thinking_tokens),
  }
  if (totalTokens(counts) === 0) return null
  const messageId = asString(message.id)
  const requestId = asString(entry.requestId)
  return {
    tool: "claude",
    model: asString(message.model) ?? "unknown",
    time: Date.parse(timestamp),
    ...counts,
    dedupKey: messageId && requestId ? `claude:${messageId}:${requestId}` : null,
  }
}

function probeEnv(env: Env): NodeJS.ProcessEnv {
  const vars: NodeJS.ProcessEnv = { DISABLE_AUTOUPDATER: "1" }
  for (const [key, value] of Object.entries(env.vars)) {
    if (/^(CLAUDE_|ANTHROPIC_)/.test(key) || key === "CLAUDECODE") continue
    vars[key] = value
  }
  return vars
}

async function probe(env: Env): Promise<Limits> {
  return firstJsonReply({
    command: "claude",
    args: probeArgs,
    env: probeEnv(env),
    stdinLines: probeRequests.map((request) => JSON.stringify(request)),
    pick: (message) => {
      const outer = asObject(message)
      const response = asObject(outer?.response)
      if (outer?.type !== "control_response" || response?.request_id !== "u") return undefined
      return parseClaudeUsage(response.response)
    },
  })
}

const projectsDir = (env: Env) => join(env.home, ".claude", "projects")

export const claude: Provider = {
  id: "claude",
  name: "Claude",
  detect: (env) => which(env, "claude") !== null || exists(projectsDir(env)),
  limits: { probe, pace: "activity" },
  usage: {
    kind: "jsonl",
    roots: (env) => [projectsDir(env)],
    match: (path) => path.endsWith(".jsonl"),
    prefilter: '"usage"',
    parseLine: parseClaudeLine,
  },
}
