import assert from "node:assert/strict"
import { test } from "node:test"
import { createTestApp } from "tui"
import { handleKey, type State } from "../../src/state.ts"
import { drawApp } from "../../src/view/root.ts"
import { fixtureState } from "./fixture-state.ts"

function open(state: State, columns = 80, rows = 24) {
  return createTestApp({
    columns,
    rows,
    mouse: true,
    view: (frame) => drawApp(frame, state),
    keys: (key) => handleKey(state, key),
  })
}

test("the header shows the tabs and the clock", () => {
  const app = open(fixtureState())
  const header = app.screen()[0] ?? ""
  for (const label of ["hometop", "1 Overview", "2 System", "3 AI", "4 GitHub", "Wed 9 Dec 18:42"]) {
    assert.ok(header.includes(label), `header has ${label}: ${header}`)
  }
  const active = app.find("1 Overview")
  const inactive = app.find("2 System")
  assert.ok(active && inactive)
  assert.notDeepEqual(app.cell(active.x, active.y).bg, app.cell(inactive.x, inactive.y).bg)
})

test("number keys, tab and shift+tab switch tabs", () => {
  const state = fixtureState()
  const app = open(state)
  app.press("3")
  assert.equal(state.tab, 2)
  app.press("4")
  app.press("tab")
  assert.equal(state.tab, 0)
  app.press("shift+tab")
  assert.equal(state.tab, 3)
})

test("clicking a tab label opens it", () => {
  const state = fixtureState()
  const app = open(state)
  const label = app.find("2 System")
  assert.ok(label)
  app.click(label.x + 2, label.y)
  assert.equal(state.tab, 1)
})

test("a tiny terminal asks for more room", () => {
  const app = open(fixtureState(), 50, 14)
  const lines = app.screen().map((line) => line.trim()).filter(Boolean)
  assert.deepEqual(lines, ["hometop needs at least 60×16"])
  assert.doesNotThrow(() => open(fixtureState(), 60, 16).screen())
  for (const tab of [0, 1, 2, 3] as const) {
    const state = fixtureState()
    state.tab = tab
    assert.doesNotThrow(() => open(state, 60, 16).screen())
    assert.doesNotThrow(() => open(state, 61, 17).screen())
  }
})
