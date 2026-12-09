import { mkdirSync, readFileSync } from "node:fs"
import { join } from "node:path"
import { writeAtomic } from "../core/files.ts"
import type { RollupEntry, ToolId } from "../core/types.ts"
import type { LogLimits } from "../providers/types.ts"

export type FileCursor = { size: number; mtimeMs: number; ino: number; offset: number; model?: string }

export type IndexCache = {
  version: 1
  files: Record<string, FileCursor>
  sqlite: Record<string, number>
  seen: string[]
  entries: RollupEntry[]
  lastActivity: Partial<Record<ToolId, number>>
  codexLimits: LogLimits | null
}

const fileName = "index-v1.json"

export function emptyCache(): IndexCache {
  return { version: 1, files: {}, sqlite: {}, seen: [], entries: [], lastActivity: {}, codexLimits: null }
}

const isRecord = (value: unknown) => typeof value === "object" && value !== null && !Array.isArray(value)

function hasCacheShape(parsed: Partial<IndexCache> | null): boolean {
  if (parsed?.version !== 1) return false
  const { files = {}, sqlite = {}, seen = [], entries = [], lastActivity = {} } = parsed
  return isRecord(files) && isRecord(sqlite) && Array.isArray(seen) && Array.isArray(entries) && isRecord(lastActivity)
}

export function loadCache(dir: string): IndexCache {
  try {
    const parsed = JSON.parse(readFileSync(join(dir, fileName), "utf8")) as Partial<IndexCache> | null
    if (!hasCacheShape(parsed)) return emptyCache()
    return { ...emptyCache(), ...parsed }
  } catch {
    return emptyCache()
  }
}

export function saveCache(dir: string, cache: IndexCache): void {
  mkdirSync(dir, { recursive: true })
  writeAtomic(join(dir, fileName), JSON.stringify(cache))
}
