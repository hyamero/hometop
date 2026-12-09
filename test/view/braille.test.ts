import assert from "node:assert/strict"
import { test } from "node:test"
import { createTestApp } from "tui"
import { brailleColumns, drawBraille, heatColor } from "../../src/view/braille.ts"

test("a full pair of values fills every dot", () => {
  assert.deepEqual(brailleColumns([4, 4], 4, 1), ["⣿"])
})

test("zero values leave the cell blank", () => {
  assert.deepEqual(brailleColumns([0, 0], 4, 1), [" "])
})

test("a half value fills the bottom two dots of its own column", () => {
  assert.deepEqual(brailleColumns([2, 0], 4, 1), ["⡄"])
})

test("values taller than one row spill into the rows above", () => {
  assert.deepEqual(brailleColumns([8, 4], 8, 2), ["⡇", "⣿"])
})

test("heat runs from green when idle to red when full", () => {
  assert.equal(heatColor(0), 0x62c073)
  assert.equal(heatColor(1), 0xff6166)
})

test("drawing right-aligns the newest values in braille cells", () => {
  const app = createTestApp({
    columns: 4,
    rows: 1,
    view: (frame) => drawBraille(frame, frame.rect, [1, 2, 3, 4], { ceiling: 4 }),
  })
  const line = app.screen()[0] ?? ""
  assert.match(line, /^ {2}[⠀-⣿]{2}$/)
})

test("a one-row strip takes its colour from the value, not the row", () => {
  const colors: number[] = []
  const app = createTestApp({
    columns: 2,
    rows: 1,
    view: (frame) => drawBraille(frame, frame.rect, [1, 1, 4, 4], { ceiling: 4 }),
  })
  colors.push(...[0, 1].map((x) => Number.parseInt(String(app.cell(x, 0).fg).replace("#", ""), 16)))
  assert.notEqual(colors[0], colors[1])
})
