import assert from "node:assert/strict"
import { test } from "node:test"
import { RED } from "../../src/view/palette.ts"
import { fixtureState } from "./fixture-state.ts"
import { open, screenText } from "./helpers.ts"

test("overview at 80×24", (t) => {
  t.assert.snapshot(screenText(open(fixtureState())))
})

test("overview at 200×50", (t) => {
  t.assert.snapshot(screenText(open(fixtureState(), 200, 50)))
})

test("a card shows the time until its window resets", () => {
  assert.match(screenText(open(fixtureState(), 120, 40)), /5h .*5% +↻ 2h13m/)
})

test("a window above 90% is drawn in red", () => {
  const state = fixtureState()
  const claude = state.limits.claude?.value?.windows[0]
  assert.ok(claude)
  claude.usedPercent = 95
  const app = open(state)
  const at = app.find("95%")
  assert.ok(at)
  assert.equal(app.cell(at.x, at.y).fg, `#${RED.toString(16)}`)
})

test("a failed probe keeps the usage lines", () => {
  const state = fixtureState()
  state.limits.claude = { value: null, error: "timed out", at: state.now }
  const screen = screenText(open(state, 120, 40))
  assert.match(screen, /limits unavailable/)
  assert.match(screen, /today/)
})

test("tools beyond two cards get one line each at 80 columns", () => {
  const lines = open(fixtureState()).screen()
  const copilot = lines.find((line) => line.includes("Copilot"))
  assert.ok(copilot)
  assert.match(copilot, /chat +12%/)
  assert.doesNotMatch(copilot, /[╭╮]/)
})

test("without AI tools there are no usage lines", () => {
  const state = fixtureState()
  state.detected = []
  assert.doesNotMatch(screenText(open(state)), /today/)
})

test("cards show indexing progress before the first usage", () => {
  const state = fixtureState()
  state.usage = null
  state.indexing = { done: 37, total: 100 }
  assert.match(screenText(open(state, 120, 40)), /indexing… 37%/)
})

test("codex falls back to limits from its logs", () => {
  const state = fixtureState()
  state.limits.codex = { value: null, error: "codex exited", at: state.now }
  const fallback = { plan: "team", windows: [{ id: "5h", label: "5h", usedPercent: 44, resetsAt: null }], notes: [] }
  if (state.usage) state.usage.codexLimits = { at: state.now - 60_000, limits: fallback }
  const screen = screenText(open(state, 120, 40))
  assert.match(screen, /Codex · Team · from logs/)
  assert.match(screen, /44%/)
})

test("github unavailable is one line", () => {
  const state = fixtureState()
  state.github = { calendar: null, at: 0, error: "gh not found" }
  assert.match(screenText(open(state)), /GitHub unavailable: gh not found/)
})

test("a wide overview fits the whole year and its stats", () => {
  const lines = open(fixtureState(), 200, 50).screen()
  const top = lines.findIndex((line) => line.includes("github"))
  assert.match(lines.slice(top).join("\n"), /longest streak/)
  const sundays = (lines[top + 1] ?? "").match(/▀▀/g) ?? []
  assert.ok(sundays.length >= 52, `${sundays.length} weeks shown`)
})

test("a card says it is checking limits before the first probe returns", () => {
  const state = fixtureState()
  delete state.limits.claude
  const screen = screenText(open(state, 120, 40))
  assert.match(screen, /checking limits…/)
  assert.doesNotMatch(screen, /limits unavailable/)
})

test("a usage error replaces the indexing note on cards", () => {
  const state = fixtureState()
  state.usage = null
  state.indexing = null
  state.usageError = "cache not saved: ENOTDIR"
  const screen = screenText(open(state, 120, 40))
  assert.match(screen, /usage unavailable/)
  assert.doesNotMatch(screen, /indexing…/)
})

test("a kept limit whose window has reset shows no percentage and is marked stale", () => {
  const state = fixtureState()
  const kept = state.limits.claude?.value
  assert.ok(kept)
  const fiveHour = kept.windows.find((window) => window.id === "5h")
  assert.ok(fiveHour)
  fiveHour.usedPercent = 95
  fiveHour.resetsAt = state.now - 60_000
  state.limits.claude = { value: kept, error: "timed out", at: state.now }
  const lines = open(state, 120, 40).screen()
  const title = lines.find((line) => line.includes("Claude ·"))
  assert.match(title ?? "", /stale/)
  const row = lines.find((line) => line.includes("5h")) ?? ""
  assert.doesNotMatch(row, /95%/)
  assert.match(row, /—/)
})

test("a reset ten or more hours away fits inside the card", () => {
  const state = fixtureState()
  const kept = state.limits.codex?.value
  assert.ok(kept)
  const week = kept.windows.find((window) => window.id === "week")
  assert.ok(week)
  week.resetsAt = state.now + (14 * 60 + 55) * 60_000
  const row = open(state, 120, 40).screen().find((line) => line.includes("↻ 14h55m")) ?? ""
  assert.match(row, /↻ 14h55m\s*│/)
})

test("the tokens chart never grows past its cap on a big terminal", () => {
  const lines = open(fixtureState(), 200, 50).screen()
  const top = lines.findIndex((line) => line.includes("³tokens"))
  const bottom = lines.findIndex((line, index) => index > top && line.includes("╰"))
  assert.ok(bottom - top + 1 <= 14, `tokens box is ${bottom - top + 1} rows`)
})
