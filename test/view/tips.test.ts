import assert from "node:assert/strict"
import { test } from "node:test"
import { fixtureState } from "./fixture-state.ts"
import { hover, open, screenText } from "./helpers.ts"

function hoverText(app: ReturnType<typeof open>, label: string, offset = 2) {
  const at = app.find(label)
  assert.ok(at, `no ${label}`)
  hover(app, at.x + offset, at.y)
  return screenText(app)
}

test("hovering a limit meter shows when the window resets", () => {
  const screen = hoverText(open(fixtureState()), "5h ", 8)
  assert.match(screen, /Claude · 5h/)
  assert.match(screen, /used\s+5%/)
  assert.match(screen, /resets\s+Wed 9 Dec 20:55/)
  assert.match(screen, /in\s+2h 13m/)
})

test("hovering today's usage splits the tokens and the cost", () => {
  const screen = hoverText(open(fixtureState()), "today ")
  assert.match(screen, /Claude · today/)
  assert.match(screen, /input\s+28(\.0)?K/)
  assert.match(screen, /cache read\s+1\.4M/)
  assert.match(screen, /cost\s+\$1\.96/)
})

test("hovering a contribution square shows its day and count", () => {
  const state = fixtureState()
  const app = open(state, 120, 40)
  const lines = app.screen()
  const gridTop = lines.findIndex((line) => /(?:[■█]+ ){3}/.test(line))
  assert.ok(gridTop > 0)
  const row = gridTop + 3
  const column = (lines[row] ?? "").search(/[■█](?=[^■█]*│\s*$)/)
  hover(app, column, row)
  assert.match(screenText(app), /Wed 9 Dec 2026[\s\S]*contributions?\s+\d+/)
})

test("hovering a process row shows its full name", () => {
  const state = fixtureState()
  state.tab = 1
  const first = state.processes[0]
  assert.ok(first)
  first.name = "WindowServer with a name far too long for any column here"
  const screen = hoverText(open(state, 80, 24), "  409 ", 3)
  assert.match(screen, /WindowServer with a name far too long/)
  assert.match(screen, /pid\s+409/)
})
