import assert from "node:assert/strict"
import { statSync, writeFileSync } from "node:fs"
import { test } from "node:test"
import { emptyCache } from "../../src/logs/cache.ts"
import { Rollup } from "../../src/logs/rollup.ts"
import { scanAll } from "../../src/logs/scan.ts"
import { append, claudeFile, extraClaudeLine, fixtureHome, fixtureTotals, totalsByTool } from "./helpers.ts"

async function freshScan() {
  const env = fixtureHome()
  const cache = emptyCache()
  const rollup = new Rollup()
  const progress: [number, number][] = []
  const result = await scanAll(env, cache, rollup, (done, total) => progress.push([done, total]))
  return { env, cache, rollup, progress, result }
}

test("the first scan counts every fixture record once", async () => {
  const { rollup, result, progress } = await freshScan()
  assert.equal(result.changed, true)
  assert.deepEqual(totalsByTool(rollup.entries()), fixtureTotals)
  const last = progress.at(-1)
  assert.ok(last && last[0] === last[1] && last[1] > 0)
})

test("a rescan without changes reads nothing new", async () => {
  const { env, cache, rollup } = await freshScan()
  assert.deepEqual(await scanAll(env, cache, rollup, () => {}), { changed: false })
})

test("appended lines are read from the stored offset", async () => {
  const { env, cache, rollup } = await freshScan()
  const path = claudeFile(env)
  const before = cache.files[path]?.offset ?? 0
  const line = extraClaudeLine("msg_new", 1000)
  append(path, line)
  assert.deepEqual(await scanAll(env, cache, rollup, () => {}), { changed: true })
  assert.equal(cache.files[path]?.offset, before + Buffer.byteLength(line))
  assert.equal(totalsByTool(rollup.entries()).claude?.input, fixtureTotals.claude.input + 1000)
})

test("a line without its newline waits until it is complete", async () => {
  const { env, cache, rollup } = await freshScan()
  const path = claudeFile(env)
  const line = extraClaudeLine("msg_partial", 7)
  append(path, line.slice(0, 40))
  assert.deepEqual(await scanAll(env, cache, rollup, () => {}), { changed: false })
  append(path, line.slice(40))
  await scanAll(env, cache, rollup, () => {})
  await scanAll(env, cache, rollup, () => {})
  assert.equal(totalsByTool(rollup.entries()).claude?.input, fixtureTotals.claude.input + 7)
})

test("a truncated file is reread from the start without double counting", async () => {
  const { env, cache, rollup } = await freshScan()
  const path = claudeFile(env)
  writeFileSync(path, extraClaudeLine("msg_1", 3, "req_1"))
  await scanAll(env, cache, rollup, () => {})
  assert.equal(cache.files[path]?.offset, statSync(path).size)
  assert.deepEqual(totalsByTool(rollup.entries()).claude, fixtureTotals.claude)
})

test("a malformed line is skipped and the next line counts", async () => {
  const { env, cache, rollup } = await freshScan()
  const path = claudeFile(env)
  append(path, `{"type":"assistant","usage":garbage\n${extraClaudeLine("msg_after", 5)}`)
  await scanAll(env, cache, rollup, () => {})
  assert.equal(totalsByTool(rollup.entries()).claude?.input, fixtureTotals.claude.input + 5)
})

test("codex rate limits in the logs are kept", async () => {
  const { cache } = await freshScan()
  assert.equal(cache.codexLimits?.at, Date.parse("2026-12-03T03:14:15.767Z"))
  assert.deepEqual(
    cache.codexLimits?.limits.windows.map((window) => window.usedPercent),
    [4, 11.5],
  )
})
