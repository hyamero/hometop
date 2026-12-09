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

test("meters, token rows and processes show no hover tip", () => {
  for (const [tab, label] of [
    [0, "5h "],
    [0, "today "],
    [1, "  409 "],
  ] as const) {
    const state = fixtureState()
    state.tab = tab
    const app = open(state, 80, 24)
    const before = screenText(app)
    assert.equal(hoverText(app, label), before, label)
  }
})

test("hovering a contribution square shows its day and count", () => {
  const state = fixtureState()
  const app = open(state, 120, 40)
  const lines = app.screen()
  const gridTop = lines.findIndex((line) => /(?:▀ ){3}/.test(line))
  assert.ok(gridTop > 0)
  const row = gridTop + 3
  const column = (lines[row] ?? "").search(/▀(?=[^▀]*│\s*$)/)
  hover(app, column, row)
  assert.match(screenText(app), /Wed 9 Dec 2026[\s\S]*contributions?\s+\d+/)
})

test("a wide github box draws small squares seven rows tall, stats beside, and hover still works", () => {
  const state = fixtureState()
  const app = open(state, 200, 60)
  const lines = app.screen()
  const top = lines.findIndex((line) => line.includes("github"))
  const bottom = lines.findIndex((line, index) => index > top && line.includes("╰"))
  assert.equal(bottom - top - 1, 7, "one row per weekday")
  const box = lines.slice(top + 1, bottom)
  assert.ok(box.every((line) => /(?:▀ ){10}/.test(line)), "squares sit one column apart")
  assert.match(box.join("\n"), /932 contributions/)
  assert.match(box.join("\n"), /current streak/)
  const row = top + 1 + 3
  const column = (lines[row] ?? "").search(/▀(?=[^▀]*│\s*$)/)
  hover(app, column, row)
  assert.match(screenText(app), /Wed 9 Dec 2026[\s\S]*contributions?\s+\d+/)
})
