import { join } from "node:path"
import { asArray, asNumber, asObject, asString, parseJsonObject, totalTokens } from "../core/json.ts"
import { type Env, exists, which } from "../core/paths.ts"
import type { UsageRecord } from "../core/types.ts"
import type { FileState, Provider, UsageSource } from "./types.ts"

function toRecord(value: unknown): UsageRecord | null {
  const message = asObject(value)
  const tokens = asObject(message?.tokens)
  const id = asString(message?.id)
  const timestamp = asString(message?.timestamp)
  if (!message || message.type !== "gemini" || !tokens || !id || !timestamp) return null
  const cached = asNumber(tokens.cached)
  const thoughts = asNumber(tokens.thoughts)
  // Gemini's `input` already includes `cached`, and `thoughts` are billed as output.
  const counts = {
    input: Math.max(0, asNumber(tokens.input) - cached) + asNumber(tokens.tool),
    output: asNumber(tokens.output) + thoughts,
    cacheWrite: 0,
    cacheRead: cached,
    reasoning: thoughts,
  }
  if (totalTokens(counts) === 0) return null
  return {
    tool: "gemini",
    model: asString(message.model) ?? "unknown",
    time: Date.parse(timestamp),
    ...counts,
    dedupKey: `gemini:${id}`,
  }
}

export function parseGeminiLine(line: string, _file: FileState): UsageRecord | null {
  return toRecord(parseJsonObject(line))
}

export function parseGeminiDocument(text: string, _file: FileState): UsageRecord[] {
  const messages = asArray(parseJsonObject(text)?.messages)
  return messages.map(toRecord).filter((record) => record !== null)
}

const tmpDir = (env: Env) => join(env.home, ".gemini", "tmp")

export const geminiLegacy: UsageSource = {
  kind: "json",
  roots: (env) => [tmpDir(env)],
  match: (path) => /\/chats\/.*\.json$/.test(path),
  parseDocument: parseGeminiDocument,
}

export const gemini: Provider = {
  id: "gemini",
  name: "Gemini",
  detect: (env) => which(env, "gemini") !== null || exists(tmpDir(env)),
  usage: {
    kind: "jsonl",
    roots: (env) => [tmpDir(env)],
    match: (path) => /\/chats\/.*\.jsonl$/.test(path),
    prefilter: '"tokens"',
    parseLine: parseGeminiLine,
  },
}
