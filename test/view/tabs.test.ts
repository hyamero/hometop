import assert from "node:assert/strict"
import { test } from "node:test"
import type { Tab } from "../../src/state.ts"
import { fixtureState } from "./fixture-state.ts"
import { open, screenText } from "./helpers.ts"

function openTab(tab: Tab, columns = 80, rows = 24) {
  const state = fixtureState()
  state.tab = tab
  return { state, app: open(state, columns, rows) }
}

const tabNames = ["overview", "system", "ai"]

for (const tab of [1, 2] as const) {
  for (const [columns, rows] of [
    [80, 24],
    [200, 50],
  ] as const) {
    test(`${tabNames[tab]} tab at ${columns}×${rows}`, (t) => {
      t.assert.snapshot(screenText(openTab(tab, columns, rows).app))
    })
  }
}

const firstProcessRow = (lines: string[]) => {
  const header = lines.findIndex((line) => /PID +NAME/.test(line))
  return lines[header + 1] ?? ""
}

test("left and right change the process sort, up and down scroll", () => {
  const { app } = openTab(1)
  assert.match(firstProcessRow(app.screen()), /WindowServer/)
  app.press("right")
  assert.match(firstProcessRow(app.screen()), /Google Chrome Helper/)
  assert.match(screenText(app), /← mem →/)
  app.press("down")
  assert.match(firstProcessRow(app.screen()), /Code Helper/)
  app.press("left")
  assert.match(firstProcessRow(app.screen()), /WindowServer/)
})

test("the ai tab lists every limit window and per-model usage", () => {
  const screen = screenText(openTab(2).app)
  assert.match(screen, /week Fable/)
  assert.match(screen, /2 banked resets/)
  assert.match(screen, /claude-opus-5-5/)
  assert.match(screen, /gpt-6\.2-sol/)
})

test("token table cells stay separate at the minimum width", () => {
  const lines = openTab(2, 60, 24).app.screen()
  const row = lines.find((line) => line.includes("Claude   ")) ?? ""
  const cells = row.replace(/│/g, "").trim().split(/\s+/).slice(2)
  assert.ok(cells.length >= 3, row)
  for (const cell of cells) assert.match(cell, /^(—|\d+(\.\d)?[KMB]?|\$\d+(\.\d+)?[K]?)$/, row)
})

test("boxes that don't fit step aside and the hint bar marks them", () => {
  const state = fixtureState()
  state.detected = ["claude", "codex", "opencode", "gemini", "copilot"]
  state.indexing = { done: 1, total: 2 }
  const lines = open(state, 80, 20).screen()
  assert.match(lines.at(-1) ?? "", /⁴github⋯/)
  assert.doesNotMatch(lines.join("\n"), /this year/)
})

test("hiding mem and net gives their rows to disks and proc", (t) => {
  const state = fixtureState()
  state.tab = 1
  state.config.hidden.system = ["mem", "net"]
  const screen = screenText(open(state, 80, 24))
  assert.doesNotMatch(screen, /²mem├/)
  t.assert.snapshot(screen)
})

test("hiding every box leaves a note on how to bring them back", () => {
  const state = fixtureState()
  state.config.hidden.overview = ["mac", "ai", "tokens", "github"]
  assert.match(screenText(open(state)), /every box is hidden/)
})
