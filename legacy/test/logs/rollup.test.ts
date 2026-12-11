import assert from "node:assert/strict"
import { test } from "node:test"
import type { UsageRecord } from "../../src/core/types.ts"
import { emptyCache } from "../../src/logs/cache.ts"
import { Rollup } from "../../src/logs/rollup.ts"

const at = (day: number, hour: number) => new Date(2026, 11, day, hour).getTime()

const record = (overrides: Partial<UsageRecord>): UsageRecord => ({
  tool: "claude",
  model: "claude-opus-5-5",
  time: at(9, 10),
  input: 10,
  output: 5,
  cacheWrite: 0,
  cacheRead: 100,
  reasoning: 1,
  dedupKey: null,
  ...overrides,
})

test("duplicate keys count once, null keys always count", () => {
  const rollup = new Rollup()
  assert.equal(rollup.add(record({ dedupKey: "a" })), true)
  assert.equal(rollup.add(record({ dedupKey: "a" })), false)
  assert.equal(rollup.add(record({})), true)
  assert.equal(rollup.add(record({})), true)
  assert.deepEqual(rollup.entries(), [
    { day: "2026-12-09", tool: "claude", model: "claude-opus-5-5", input: 30, output: 15, cacheWrite: 0, cacheRead: 300, reasoning: 3 },
  ])
})

test("records bucket by local day, tool and model", () => {
  const rollup = new Rollup()
  rollup.add(record({ time: at(9, 23) }))
  rollup.add(record({ time: at(10, 0) }))
  rollup.add(record({ time: at(10, 1), tool: "codex", model: "gpt-6.2-sol" }))
  rollup.add(record({ time: at(10, 2), input: 0, output: 0, cacheRead: 0, reasoning: 0 }))
  assert.deepEqual(
    rollup.entries().map((entry) => `${entry.day} ${entry.tool} ${entry.model} ${entry.input}`),
    ["2026-12-09 claude claude-opus-5-5 10", "2026-12-10 claude claude-opus-5-5 10", "2026-12-10 codex gpt-6.2-sol 10"],
  )
  assert.deepEqual(rollup.lastActivity(), { claude: at(10, 0), codex: at(10, 1) })
})

test("a rollup restores from a cache snapshot", () => {
  const rollup = new Rollup()
  rollup.add(record({ dedupKey: "a" }))
  const cache = { ...emptyCache(), ...rollup.snapshot() }
  const restored = Rollup.from(cache)
  assert.equal(restored.add(record({ dedupKey: "a" })), false)
  assert.deepEqual(restored.entries(), rollup.entries())
  assert.deepEqual(restored.lastActivity(), rollup.lastActivity())
})
