import assert from "node:assert/strict"
import { test } from "node:test"
import { fixtureState } from "./fixture-state.ts"
import { open } from "./helpers.ts"

test("the header shows the tabs and the clock", () => {
  const app = open(fixtureState())
  const header = app.screen()[0] ?? ""
  for (const label of ["hometop", "Overview", "System", "AI", "Wed 9 Dec 18:42"]) {
    assert.ok(header.includes(label), `header has ${label}: ${header}`)
  }
  assert.ok(!header.includes("GitHub"), header)
  const active = app.find("Overview")
  const inactive = app.find("System")
  assert.ok(active && inactive)
  assert.notDeepEqual(app.cell(active.x, active.y).bg, app.cell(inactive.x, inactive.y).bg)
})

test("tab, shift+tab and the tab letters switch tabs", () => {
  const state = fixtureState()
  const app = open(state)
  app.press("tab")
  assert.equal(state.tab, 1)
  app.press("tab")
  app.press("tab")
  assert.equal(state.tab, 0)
  app.press("shift+tab")
  assert.equal(state.tab, 2)
  app.press("s")
  assert.equal(state.tab, 1)
  app.press("o")
  assert.equal(state.tab, 0)
})

test("number keys hide and show the boxes of the current tab", () => {
  const state = fixtureState()
  const app = open(state)
  app.press("2")
  assert.deepEqual(state.config.hidden.overview, ["ai"])
  app.press("2")
  assert.deepEqual(state.config.hidden.overview, [])
  app.press("s")
  app.press("5")
  assert.deepEqual(state.config.hidden.system, ["proc"])
  app.press("9")
  assert.deepEqual(state.config.hidden.system, ["proc"])
})

test("m and escape open the menu, ? opens help", () => {
  const state = fixtureState()
  const app = open(state)
  app.press("m")
  assert.deepEqual(state.menu, { page: "main", index: 0 })
  state.menu = null
  app.press("escape")
  assert.deepEqual(state.menu, { page: "main", index: 0 })
  state.menu = null
  app.press("?")
  assert.deepEqual(state.menu, { page: "help", index: 0 })
})

test("clicking a tab label opens it", () => {
  const state = fixtureState()
  const app = open(state)
  const label = app.find("System")
  assert.ok(label)
  app.click(label.x + 2, label.y)
  assert.equal(state.tab, 1)
})

test("a tiny terminal asks for more room", () => {
  const app = open(fixtureState(), 50, 14)
  const lines = app.screen().map((line) => line.trim()).filter(Boolean)
  assert.deepEqual(lines, ["hometop needs at least 60×16"])
  assert.doesNotThrow(() => open(fixtureState(), 60, 16).screen())
  for (const tab of [0, 1, 2] as const) {
    const state = fixtureState()
    state.tab = tab
    assert.doesNotThrow(() => open(state, 60, 16).screen())
    assert.doesNotThrow(() => open(state, 61, 17).screen())
  }
})
