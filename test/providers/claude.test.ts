import assert from "node:assert/strict"
import { readFileSync } from "node:fs"
import { test } from "node:test"
import { claude, parseClaudeLine, parseClaudeUsage } from "../../src/providers/claude.ts"

const fixture = (name: string) => new URL(`../fixtures/claude/${name}`, import.meta.url)
const usageResponse = JSON.parse(readFileSync(fixture("get-usage.json"), "utf8")).response.response

test("parseClaudeUsage maps the rate limit windows", () => {
  assert.deepEqual(parseClaudeUsage(usageResponse), {
    plan: "team",
    windows: [
      { id: "5h", label: "5h", usedPercent: 9.6, resetsAt: Date.parse("2026-12-09T14:00:00.897Z") },
      { id: "week", label: "week", usedPercent: 54.2, resetsAt: Date.parse("2026-12-11T00:00:00.897Z") },
      { id: "week-fable", label: "week Fable", usedPercent: 0, resetsAt: Date.parse("2026-12-11T00:00:00Z") },
    ],
    notes: [],
  })
})

test("parseClaudeUsage adds opus, sonnet and extra usage", () => {
  const rateLimits = {
    ...usageResponse.rate_limits,
    five_hour: { utilization: 12, resets_at: null },
    seven_day_opus: { utilization: 40, utilization_precise: 40.5, resets_at: "2026-12-11T00:00:00Z" },
    seven_day_sonnet: { utilization: 3, resets_at: "2026-12-11T00:00:00Z" },
    extra_usage: { is_enabled: true, monthly_limit: 5000, used_credits: 1234, currency: "EUR", decimal_places: 2 },
    model_scoped: [],
  }
  const limits = parseClaudeUsage({ ...usageResponse, rate_limits: rateLimits })
  assert.deepEqual(
    limits.windows.map((window) => [window.id, window.label, window.usedPercent]),
    [
      ["5h", "5h", 12],
      ["week", "week", 54.2],
      ["week-opus", "week Opus", 40.5],
      ["week-sonnet", "week Sonnet", 3],
    ],
  )
  assert.equal(limits.windows[0]?.resetsAt, null)
  assert.deepEqual(limits.notes, ["extra usage 12.34/50.00 EUR"])
})

test("parseClaudeUsage throws when rate limits are unavailable", () => {
  assert.throws(() => parseClaudeUsage({ rate_limits_available: false }))
  assert.throws(() => parseClaudeUsage(null))
})

test("parseClaudeLine reads assistant usage and skips the rest", () => {
  const lines = readFileSync(fixture("session.jsonl"), "utf8").split("\n").filter(Boolean)
  const file = { path: "/x/session.jsonl" }
  const records = lines.map((line) => parseClaudeLine(line, file))
  const first = {
    tool: "claude",
    model: "claude-opus-5-5",
    time: Date.parse("2026-12-07T04:02:59.306Z"),
    input: 2,
    cacheWrite: 27527,
    cacheRead: 21759,
    output: 482,
    reasoning: 292,
    dedupKey: "claude:msg_1:req_1",
  }
  assert.deepEqual(records[0], first)
  assert.deepEqual(records[1], first)
  assert.equal(records[2], null)
  assert.equal(records[3], null)
  assert.equal(records[4], null)
  assert.equal(records[5]?.dedupKey, null)
  assert.equal(records[5]?.reasoning, 0)
  assert.equal(records[5]?.output, 20)
})

test("claude usage prefilter", () => {
  assert.equal(claude.usage?.kind, "jsonl")
  assert.equal(claude.usage?.kind === "jsonl" && claude.usage.prefilter, '"usage"')
})
