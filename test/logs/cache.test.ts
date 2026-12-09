import assert from "node:assert/strict"
import { mkdtempSync, readdirSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { test } from "node:test"
import { emptyCache, loadCache, saveCache } from "../../src/logs/cache.ts"

const tempDir = () => mkdtempSync(join(tmpdir(), "hometop-cache-"))

test("loadCache returns an empty cache for missing, old or corrupt files", () => {
  assert.deepEqual(loadCache(join(tempDir(), "missing")), emptyCache())
  const old = tempDir()
  writeFileSync(join(old, "index-v1.json"), '{"version":0}')
  assert.deepEqual(loadCache(old), emptyCache())
  const corrupt = tempDir()
  writeFileSync(join(corrupt, "index-v1.json"), "{not json")
  assert.deepEqual(loadCache(corrupt), emptyCache())
})

test("saveCache round-trips atomically", () => {
  const dir = join(tempDir(), "nested")
  const cache = {
    ...emptyCache(),
    files: { "/a.jsonl": { size: 10, mtimeMs: 5, ino: 7, offset: 10, model: "m" } },
    sqlite: { "/oc.db": 42 },
    seen: ["k"],
    lastActivity: { claude: 1 },
  }
  saveCache(dir, cache)
  assert.deepEqual(loadCache(dir), cache)
  assert.deepEqual(readdirSync(dir), ["index-v1.json"])
})

test("loadCache discards a version 1 file with the wrong shape", () => {
  const dir = mkdtempSync(join(tmpdir(), "hometop-cache-"))
  writeFileSync(join(dir, "index-v1.json"), JSON.stringify({ version: 1, seen: {}, entries: "x", files: [], sqlite: null }))
  assert.deepEqual(loadCache(dir), emptyCache())
})
