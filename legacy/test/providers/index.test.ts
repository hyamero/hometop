import assert from "node:assert/strict"
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { test } from "node:test"
import type { Env } from "../../src/core/paths.ts"
import { detectTools, usageSources } from "../../src/providers/index.ts"

function tempEnv(): Env {
  const home = mkdtempSync(join(tmpdir(), "hometop-home-"))
  return { home, path: "", cacheHome: join(home, ".cache"), dataHome: join(home, ".local", "share"), vars: {} }
}

test("detectTools finds tools by their data directories", () => {
  const env = tempEnv()
  mkdirSync(join(env.home, ".codex", "sessions"), { recursive: true })
  assert.deepEqual(detectTools(env), ["codex"])
  mkdirSync(join(env.dataHome, "opencode"), { recursive: true })
  writeFileSync(join(env.dataHome, "opencode", "opencode.db"), "")
  assert.deepEqual(detectTools(env), ["codex", "opencode"])
})

test("usageSources lists every log source", () => {
  assert.deepEqual(
    usageSources().map(({ tool, source }) => `${tool}:${source.kind}`),
    ["claude:jsonl", "codex:jsonl", "opencode:sqlite", "gemini:jsonl", "gemini:json"],
  )
})
