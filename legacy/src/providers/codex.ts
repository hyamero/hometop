import { basename, join } from "node:path"
import { asNumber, asObject, asString, parseJsonObject, type Json } from "../core/json.ts"
import { firstJsonReply } from "../core/lines.ts"
import { type Env, exists, which } from "../core/paths.ts"
import type { LimitWindow, Limits, UsageRecord } from "../core/types.ts"
import { version } from "../core/version.ts"
import type { FileState, LogLimits, Provider } from "./types.ts"

const windowNames: Record<number, { id: string; label: string }> = {
  300: { id: "5h", label: "5h" },
  10080: { id: "week", label: "week" },
}

type WindowFields = { used: string; minutes: string; resets: string }
const camelFields: WindowFields = { used: "usedPercent", minutes: "windowDurationMins", resets: "resetsAt" }
const snakeFields: WindowFields = { used: "used_percent", minutes: "window_minutes", resets: "resets_at" }

function toWindows(snapshot: Json, fields: WindowFields): LimitWindow[] {
  const slots = [snapshot.primary, snapshot.secondary].map(asObject).filter((raw) => raw !== null)
  return slots
    .sort((a, b) => asNumber(a[fields.minutes]) - asNumber(b[fields.minutes]))
    .map((raw): LimitWindow => {
      const minutes = asNumber(raw[fields.minutes])
      const name = windowNames[minutes] ?? { id: `${minutes}m`, label: `${Math.round(minutes / 60)}h` }
      const resetsAt = asNumber(raw[fields.resets])
      return { ...name, usedPercent: asNumber(raw[fields.used]), resetsAt: resetsAt > 0 ? resetsAt * 1000 : null }
    })
}

export function parseCodexRateLimits(result: unknown): Limits {
  const body = asObject(result)
  const snapshot = asObject(asObject(body?.rateLimitsByLimitId)?.codex) ?? asObject(body?.rateLimits)
  if (!body || !snapshot) throw new Error("codex rate limits unavailable")
  const notes: string[] = []
  const credits = asObject(snapshot.credits)
  if (credits?.hasCredits === true) notes.push(`credits ${asString(credits.balance) ?? asNumber(credits.balance)}`)
  const banked = asNumber(asObject(body.rateLimitResetCredits)?.availableCount)
  if (banked > 0) notes.push(`${banked} banked reset${banked === 1 ? "" : "s"}`)
  return { plan: asString(snapshot.planType), windows: toWindows(snapshot, camelFields), notes }
}

export function parseCodexLogLimits(rateLimits: unknown): Limits {
  const snapshot = asObject(rateLimits)
  if (!snapshot) throw new Error("codex log has no rate limits")
  return { plan: asString(snapshot.plan_type), windows: toWindows(snapshot, snakeFields), notes: [] }
}

function tokenCountPayload(entry: Json | null): Json | null {
  const payload = asObject(entry?.payload)
  return entry?.type === "event_msg" && payload?.type === "token_count" ? payload : null
}

export function parseCodexLine(line: string, file: FileState): UsageRecord | null {
  const entry = parseJsonObject(line)
  if (entry?.type === "turn_context") {
    const model = asString(asObject(entry.payload)?.model)
    if (model) file.model = model
    return null
  }
  const info = asObject(tokenCountPayload(entry)?.info)
  const last = asObject(info?.last_token_usage)
  const timestamp = asString(entry?.timestamp)
  if (!info || !last || !timestamp) return null
  const cacheRead = asNumber(last.cached_input_tokens)
  const cacheWrite = asNumber(last.cache_write_input_tokens)
  const total = asNumber(asObject(info.total_token_usage)?.total_tokens)
  return {
    tool: "codex",
    model: file.model ?? "unknown",
    time: Date.parse(timestamp),
    input: Math.max(0, asNumber(last.input_tokens) - cacheRead - cacheWrite),
    output: asNumber(last.output_tokens),
    cacheWrite,
    cacheRead,
    reasoning: asNumber(last.reasoning_output_tokens),
    dedupKey: total > 0 ? `codex:${basename(file.path, ".jsonl")}:${total}` : null,
  }
}

export function codexLimitsFromLine(line: string): LogLimits | null {
  const entry = parseJsonObject(line)
  const rateLimits = asObject(tokenCountPayload(entry)?.rate_limits)
  const timestamp = asString(entry?.timestamp)
  if (!rateLimits || !timestamp) return null
  return { at: Date.parse(timestamp), limits: parseCodexLogLimits(rateLimits) }
}

type RpcReply = { id?: unknown; method?: unknown; result?: unknown; error?: unknown }

async function probe(env: Env): Promise<Limits> {
  const requests = [
    { id: 1, method: "initialize", params: { clientInfo: { name: "hometop", title: "hometop", version }, capabilities: null } },
    { method: "initialized" },
    { id: 2, method: "account/rateLimits/read", params: {} },
  ]
  return firstJsonReply({
    command: "codex",
    args: ["-c", "features.plugins=false", "app-server"],
    env: env.vars,
    stdinLines: requests.map((request) => JSON.stringify(request)),
    pick: (message) => {
      const reply = message as RpcReply
      if (reply.method !== undefined || reply.id !== 2) return undefined
      if (reply.error !== undefined) throw new Error(`codex: ${JSON.stringify(reply.error)}`)
      return parseCodexRateLimits(reply.result)
    },
  })
}

const sessionsDir = (env: Env) => join(env.home, ".codex", "sessions")

export const codex: Provider = {
  id: "codex",
  name: "Codex",
  detect: (env) => which(env, "codex") !== null || exists(sessionsDir(env)),
  limits: { probe, pace: 60_000 },
  usage: {
    kind: "jsonl",
    roots: (env) => [sessionsDir(env)],
    match: (path) => path.endsWith(".jsonl"),
    prefilter: "",
    parseLine: parseCodexLine,
    limitsFromLine: codexLimitsFromLine,
  },
}
