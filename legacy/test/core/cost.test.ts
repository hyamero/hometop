import assert from "node:assert/strict"
import { test } from "node:test"
import { priceFor, summarize } from "../../src/core/cost.ts"
import type { RollupEntry } from "../../src/core/types.ts"
import { prices } from "../../src/prices.ts"

const opus = prices["claude-opus-5-5"]

test("priceFor looks up exact, unprefixed and undated names", () => {
  assert.ok(opus)
  assert.deepEqual(priceFor("claude-opus-5-5"), opus)
  assert.deepEqual(priceFor("anthropic/claude-opus-5-5"), opus)
  assert.deepEqual(priceFor("claude-opus-5-5-20261101"), opus)
  assert.deepEqual(priceFor("claude-opus-5-5@20261101"), opus)
  assert.equal(priceFor("made-up-model"), null)
})

const entry = (day: string, model: string, input: number, output: number): RollupEntry => ({
  day,
  tool: "claude",
  model,
  input,
  output,
  cacheWrite: 10,
  cacheRead: 100,
  reasoning: 5,
})

test("summarize sums tokens and cost in range", () => {
  assert.ok(opus)
  const entries = [
    entry("2026-12-08", "claude-opus-5-5", 1000, 200),
    entry("2026-12-09", "claude-opus-5-5", 3000, 400),
    entry("2026-12-01", "claude-opus-5-5", 9999, 9999),
  ]
  const summary = summarize(entries, { from: "2026-12-03", to: "2026-12-09" })
  assert.equal(summary.input, 4000)
  assert.equal(summary.output, 600)
  assert.equal(summary.cacheWrite, 20)
  assert.equal(summary.cacheRead, 200)
  assert.equal(summary.reasoning, 10)
  assert.equal(summary.tokens, 4000 + 600 + 20 + 200)
  const expected = 4000 * opus.input + 600 * opus.output + 20 * opus.cacheWrite + 200 * opus.cacheRead
  assert.ok(Math.abs(summary.cost - expected) < 1e-12)
  assert.equal(summary.unpriced, false)
})

test("summarize flags unknown models as unpriced and filters by tool and model", () => {
  const entries = [entry("2026-12-09", "claude-opus-5-5", 1000, 0), { ...entry("2026-12-09", "mystery", 50, 0), tool: "codex" as const }]
  assert.equal(summarize(entries, { from: "2026-12-09", to: "2026-12-09" }).unpriced, true)
  assert.equal(summarize(entries, { tool: "claude", from: "2026-12-09", to: "2026-12-09" }).unpriced, false)
  assert.equal(summarize(entries, { model: "mystery", from: "2026-12-09", to: "2026-12-09" }).input, 50)
})
