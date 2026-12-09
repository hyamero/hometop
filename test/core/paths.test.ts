import assert from "node:assert/strict"
import { chmodSync, mkdtempSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { test } from "node:test"
import { cacheDir, type Env, which } from "../../src/core/paths.ts"

function envWithPath(path: string): Env {
  return { home: "/h", path, cacheHome: "/h/.cache", dataHome: "/h/.local/share", vars: {} }
}

test("which finds an executable on the path", () => {
  const dir = mkdtempSync(join(tmpdir(), "hometop-which-"))
  writeFileSync(join(dir, "tool"), "#!/bin/sh\n")
  chmodSync(join(dir, "tool"), 0o755)
  writeFileSync(join(dir, "plain"), "data")
  chmodSync(join(dir, "plain"), 0o644)
  const env = envWithPath(`/nonexistent:${dir}`)
  assert.equal(which(env, "tool"), join(dir, "tool"))
  assert.equal(which(env, "plain"), null)
  assert.equal(which(env, "missing"), null)
})

test("cacheDir lives under the cache home", () => {
  assert.equal(cacheDir(envWithPath("")), "/h/.cache/hometop")
})
