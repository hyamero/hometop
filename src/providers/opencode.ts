import { join } from "node:path"
import type { DatabaseSync } from "node:sqlite"
import { asNumber, asObject, asString, parseJsonObject } from "../core/json.ts"
import { type Env, exists } from "../core/paths.ts"
import type { UsageRecord } from "../core/types.ts"
import type { Provider } from "./types.ts"

type MessageRow = { id: string; time_updated: number; data: string }

const messagesSince = "SELECT id, time_updated, data FROM message WHERE time_updated > ? ORDER BY time_updated"

function toRecord(row: MessageRow): UsageRecord | null {
  const data = parseJsonObject(row.data)
  const time = asObject(data?.time)
  const tokens = asObject(data?.tokens)
  if (!data || data.role !== "assistant" || !time?.completed || !tokens) return null
  const cache = asObject(tokens.cache)
  return {
    tool: "opencode",
    model: asString(data.modelID) ?? "unknown",
    time: asNumber(time.created),
    input: asNumber(tokens.input),
    output: asNumber(tokens.output),
    reasoning: asNumber(tokens.reasoning),
    cacheRead: asNumber(cache?.read),
    cacheWrite: asNumber(cache?.write),
    dedupKey: `opencode:${row.id}`,
  }
}

/** Reads only the `message` table: the same database holds OpenCode's credentials, which hometop never touches. */
export function readOpencode(db: DatabaseSync, since: number): { records: UsageRecord[]; next: number } {
  let rows: MessageRow[]
  try {
    rows = db.prepare(messagesSince).all(since) as MessageRow[]
  } catch {
    return { records: [], next: since }
  }
  const records = rows.map(toRecord).filter((record) => record !== null)
  const next = rows.reduce((max, row) => Math.max(max, row.time_updated), since)
  return { records, next }
}

const databasePath = (env: Env) => join(env.dataHome, "opencode", "opencode.db")

export const opencode: Provider = {
  id: "opencode",
  name: "OpenCode",
  detect: (env) => exists(databasePath(env)),
  usage: { kind: "sqlite", path: databasePath, read: readOpencode },
}
