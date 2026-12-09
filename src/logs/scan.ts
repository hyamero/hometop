import { type Stats, existsSync } from "node:fs"
import { open, readdir, readFile, stat } from "node:fs/promises"
import { join } from "node:path"
import { DatabaseSync } from "node:sqlite"
import type { Env } from "../core/paths.ts"
import type { UsageRecord } from "../core/types.ts"
import { usageSources } from "../providers/index.ts"
import type { FileState, LogLimits, UsageSource } from "../providers/types.ts"
import type { FileCursor, IndexCache } from "./cache.ts"
import type { Rollup } from "./rollup.ts"

type JsonlSource = Extract<UsageSource, { kind: "jsonl" }>
type JsonSource = Extract<UsageSource, { kind: "json" }>
type SqliteSource = Extract<UsageSource, { kind: "sqlite" }>
type FileSource = JsonlSource | JsonSource

type PendingFile = { path: string; stats: Stats; source: FileSource; bytes: number }

const chunkSize = 1 << 20
const newline = 0x0a

async function listFiles(root: string): Promise<string[]> {
  try {
    const names = await readdir(root, { recursive: true })
    return names.map((name) => join(root, name))
  } catch {
    return []
  }
}

async function statFile(path: string): Promise<Stats | null> {
  try {
    const stats = await stat(path)
    return stats.isFile() ? stats : null
  } catch {
    return null
  }
}

function startOffset(cursor: FileCursor | undefined, stats: Stats): number {
  if (!cursor || cursor.ino !== stats.ino || stats.size < cursor.offset) return 0
  return cursor.offset
}

function bytesToRead(source: FileSource, cursor: FileCursor | undefined, stats: Stats): number {
  if (source.kind === "jsonl") return stats.size - startOffset(cursor, stats)
  const unchanged = cursor && cursor.size === stats.size && cursor.mtimeMs === stats.mtimeMs && cursor.ino === stats.ino
  return unchanged ? 0 : stats.size
}

class Scan {
  changed = false
  done = 0
  total = 0
  readonly env: Env
  readonly cache: IndexCache
  readonly rollup: Rollup
  readonly onProgress: (done: number, total: number) => void

  constructor(env: Env, cache: IndexCache, rollup: Rollup, onProgress: (done: number, total: number) => void) {
    this.env = env
    this.cache = cache
    this.rollup = rollup
    this.onProgress = onProgress
  }

  add(record: UsageRecord | null) {
    if (record && this.rollup.add(record)) this.changed = true
  }

  noteLimits(limits: LogLimits | null) {
    if (!limits || limits.at <= (this.cache.codexLimits?.at ?? 0)) return
    this.cache.codexLimits = limits
    this.changed = true
  }

  advance(bytes: number) {
    this.done += bytes
    this.onProgress(this.done, this.total)
  }

  handleLine(source: JsonlSource, line: string, file: FileState) {
    skipMalformed(() => {
      this.add(source.parseLine(line, file))
      if (source.limitsFromLine) this.noteLimits(source.limitsFromLine(line))
    })
  }

  async readJsonl(pending: PendingFile, source: JsonlSource) {
    const previous = this.cache.files[pending.path]
    let offset = startOffset(previous, pending.stats)
    const file: FileState = { path: pending.path, model: offset > 0 ? previous?.model : undefined }
    const prefilter = Buffer.from(source.prefilter)
    const handle = await open(pending.path, "r")
    try {
      let carry = Buffer.alloc(0)
      let position = offset
      while (position < pending.stats.size) {
        const chunk = Buffer.alloc(Math.min(chunkSize, pending.stats.size - position))
        const { bytesRead } = await handle.read(chunk, 0, chunk.length, position)
        if (bytesRead === 0) break
        position += bytesRead
        const buffer = carry.length > 0 ? Buffer.concat([carry, chunk.subarray(0, bytesRead)]) : chunk.subarray(0, bytesRead)
        let lineStart = 0
        for (let end = buffer.indexOf(newline); end !== -1; end = buffer.indexOf(newline, lineStart)) {
          const line = buffer.subarray(lineStart, end)
          if (prefilter.length === 0 || line.indexOf(prefilter) !== -1) this.handleLine(source, line.toString("utf8"), file)
          lineStart = end + 1
        }
        offset += lineStart
        carry = Buffer.from(buffer.subarray(lineStart))
        this.advance(bytesRead)
      }
    } finally {
      await handle.close()
    }
    this.cache.files[pending.path] = {
      size: pending.stats.size,
      mtimeMs: pending.stats.mtimeMs,
      ino: pending.stats.ino,
      offset,
      ...(file.model ? { model: file.model } : {}),
    }
  }

  async readJson(pending: PendingFile, source: JsonSource) {
    const text = await readFile(pending.path, "utf8")
    skipMalformed(() => {
      for (const record of source.parseDocument(text, { path: pending.path })) this.add(record)
    })
    const { size, mtimeMs, ino } = pending.stats
    this.cache.files[pending.path] = { size, mtimeMs, ino, offset: size }
    this.advance(pending.bytes)
  }

  readSqlite(source: SqliteSource) {
    const path = source.path(this.env)
    if (!existsSync(path)) return
    const result = withReadOnlyDatabase(path, (db) => source.read(db, this.cache.sqlite[path] ?? 0))
    if (!result) return
    for (const record of result.records) this.add(record)
    this.cache.sqlite[path] = result.next
  }

  async readPendingFileOrSkip(file: PendingFile) {
    try {
      if (file.source.kind === "jsonl") await this.readJsonl(file, file.source)
      else await this.readJson(file, file.source)
    } catch {
      return
    }
  }
}

function skipMalformed(read: () => void): void {
  try {
    read()
  } catch {
    return
  }
}

function withReadOnlyDatabase<T>(path: string, read: (db: DatabaseSync) => T): T | null {
  let db: DatabaseSync | null = null
  try {
    db = new DatabaseSync(path, { readOnly: true })
    return read(db)
  } catch {
    return null
  } finally {
    db?.close()
  }
}

async function pendingFiles(scan: Scan, sources: FileSource[]): Promise<{ pending: PendingFile[]; present: Set<string> }> {
  const pending: PendingFile[] = []
  const present = new Set<string>()
  for (const source of sources) {
    for (const root of source.roots(scan.env)) {
      for (const path of await listFiles(root)) {
        if (!source.match(path)) continue
        const stats = await statFile(path)
        if (!stats) continue
        present.add(path)
        const bytes = bytesToRead(source, scan.cache.files[path], stats)
        if (bytes > 0) pending.push({ path, stats, source, bytes })
      }
    }
  }
  return { pending, present }
}

export async function scanAll(
  env: Env,
  cache: IndexCache,
  rollup: Rollup,
  onProgress: (done: number, total: number) => void,
): Promise<{ changed: boolean }> {
  const scan = new Scan(env, cache, rollup, onProgress)
  const sources = usageSources().map(({ source }) => source)
  const fileSources = sources.filter((source): source is FileSource => source.kind !== "sqlite")
  const { pending, present } = await pendingFiles(scan, fileSources)
  scan.total = pending.reduce((sum, file) => sum + file.bytes, 0)
  for (const file of pending) await scan.readPendingFileOrSkip(file)
  for (const source of sources) if (source.kind === "sqlite") scan.readSqlite(source)
  for (const path of Object.keys(cache.files)) if (!present.has(path)) delete cache.files[path]
  if (scan.changed) Object.assign(cache, rollup.snapshot())
  onProgress(scan.total, scan.total)
  return { changed: scan.changed }
}
