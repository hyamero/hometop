import assert from "node:assert/strict"
import { readFileSync } from "node:fs"
import { test } from "node:test"
import {
  codex,
  codexLimitsFromLine,
  parseCodexLine,
  parseCodexLogLimits,
  parseCodexRateLimits,
} from "../../src/providers/codex.ts"
import type { FileState } from "../../src/providers/types.ts"

const rolloutName = "rollout-2026-12-03T03-14-10-abc"
const fixturePath = new URL(`../fixtures/codex/${rolloutName}.jsonl`, import.meta.url)
const result = JSON.parse(readFileSync(new URL("../fixtures/codex/rate-limits.json", import.meta.url), "utf8"))
const lines = readFileSync(fixturePath, "utf8").split("\n").filter(Boolean)

const expectedWindows = [
  { id: "5h", label: "5h", usedPercent: 31, resetsAt: 1796832592000 },
  { id: "week", label: "week", usedPercent: 12, resetsAt: 1797419392000 },
]

test("parseCodexRateLimits prefers rateLimitsByLimitId.codex", () => {
  assert.deepEqual(parseCodexRateLimits(result), {
    plan: "team",
    windows: expectedWindows,
    notes: ["2 banked resets"],
  })
})

test("parseCodexRateLimits maps windows by duration, not slot", () => {
  const codexLimits = result.rateLimitsByLimitId.codex
  const swapped = {
    ...result,
    rateLimitsByLimitId: { codex: { ...codexLimits, primary: codexLimits.secondary, secondary: codexLimits.primary } },
  }
  assert.deepEqual(parseCodexRateLimits(swapped).windows, expectedWindows)
})

test("parseCodexRateLimits falls back to rateLimits and reports credits", () => {
  const fallback = {
    rateLimits: { ...result.rateLimits, credits: { hasCredits: true, unlimited: false, balance: "12.50" } },
  }
  const limits = parseCodexRateLimits(fallback)
  assert.deepEqual(
    limits.windows.map((window) => window.usedPercent),
    [0, 0],
  )
  assert.deepEqual(limits.notes, ["credits 12.50"])
})

test("parseCodexRateLimits throws without any rate limits", () => {
  assert.throws(() => parseCodexRateLimits({}))
})

test("parseCodexLine reads token counts with the turn model", () => {
  const file: FileState = { path: `/x/${rolloutName}.jsonl` }
  assert.equal(parseCodexLine(lines[0] ?? "", file), null)
  assert.equal(file.model, "gpt-6.2-sol")
  const record = {
    tool: "codex",
    model: "gpt-6.2-sol",
    time: Date.parse("2026-12-03T03:14:15.767Z"),
    input: 16493,
    cacheRead: 7040,
    cacheWrite: 0,
    output: 142,
    reasoning: 0,
    dedupKey: `codex:${rolloutName}:23675`,
  }
  assert.deepEqual(parseCodexLine(lines[1] ?? "", file), record)
  assert.deepEqual(parseCodexLine(lines[2] ?? "", file), record)
  assert.equal(parseCodexLine(lines[3] ?? "", file), null)
})

test("parseCodexLine without a turn context uses an unknown model", () => {
  assert.equal(parseCodexLine(lines[1] ?? "", { path: "/x/a.jsonl" })?.model, "unknown")
})

test("codexLimitsFromLine reads the snake-case rate limits", () => {
  assert.deepEqual(codexLimitsFromLine(lines[1] ?? ""), {
    at: Date.parse("2026-12-03T03:14:15.767Z"),
    limits: {
      plan: "team",
      windows: [
        { id: "5h", label: "5h", usedPercent: 4, resetsAt: 1796285650000 },
        { id: "week", label: "week", usedPercent: 11.5, resetsAt: 1796872450000 },
      ],
      notes: [],
    },
  })
  assert.equal(codexLimitsFromLine(lines[0] ?? ""), null)
  assert.equal(codexLimitsFromLine(lines[3] ?? ""), null)
  assert.deepEqual(parseCodexLogLimits(JSON.parse(lines[1] ?? "").payload.rate_limits).plan, "team")
})

test("codex usage reads every line", () => {
  assert.equal(codex.usage?.kind === "jsonl" && codex.usage.prefilter, "")
})
