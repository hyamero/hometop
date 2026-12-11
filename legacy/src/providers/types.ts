import type { DatabaseSync } from "node:sqlite"
import type { Env } from "../core/paths.ts"
import type { Limits, ToolId, UsageRecord } from "../core/types.ts"

export type FileState = { path: string; model?: string }

export type LogLimits = { at: number; limits: Limits }

export type UsageSource =
  | {
      kind: "jsonl"
      roots: (env: Env) => string[]
      match: (path: string) => boolean
      prefilter: string
      parseLine: (line: string, file: FileState) => UsageRecord | null
      limitsFromLine?: (line: string) => LogLimits | null
    }
  | {
      kind: "json"
      roots: (env: Env) => string[]
      match: (path: string) => boolean
      parseDocument: (text: string, file: FileState) => UsageRecord[]
    }
  | {
      kind: "sqlite"
      path: (env: Env) => string
      read: (db: DatabaseSync, since: number) => { records: UsageRecord[]; next: number }
    }

export type Provider = {
  id: ToolId
  name: string
  detect: (env: Env) => boolean
  limits?: { probe: (env: Env) => Promise<Limits>; pace: "activity" | number }
  usage?: UsageSource
}
