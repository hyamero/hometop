import assert from "node:assert/strict"
import { test } from "node:test"
import { createTestApp, text } from "tui"
import { beginHover, drawTip, isPointerMove, pointerIn, showTip } from "../../src/view/hover.ts"
import { inksFor } from "../../src/view/palette.ts"
import { hover } from "./helpers.ts"

function tipApp() {
  return createTestApp({
    columns: 40,
    rows: 10,
    mouse: true,
    keys: isPointerMove,
    view: (frame) => {
      beginHover()
      const target = { x: 30, y: 0, columns: 10, rows: 2 }
      text(frame, target.x, target.y, "target")
      if (pointerIn(frame, target)) showTip({ title: "Hello", lines: [{ label: "used", value: "42%", color: 0xff0000 }] })
      drawTip(frame, inksFor(frame))
    },
  })
}

test("a tip shows only while the pointer is over its target", () => {
  const app = tipApp()
  assert.equal(app.screen().join("\n").includes("Hello"), false)
  hover(app, 32, 1)
  const screen = app.screen().join("\n")
  assert.match(screen, /Hello/)
  assert.match(screen, /● used\s+42%/)
  hover(app, 5, 8)
  assert.equal(app.screen().join("\n").includes("Hello"), false)
})

test("a tip near the right edge opens to the left of the pointer and stays on screen", () => {
  const app = tipApp()
  hover(app, 38, 0)
  const lines = app.screen()
  const titleRow = lines.findIndex((line) => line.includes("Hello"))
  assert.ok(titleRow > 0)
  const box = lines.slice(titleRow - 1, titleRow + 3)
  for (const line of box) assert.ok(line.length <= 40)
  assert.ok((lines[titleRow] ?? "").indexOf("Hello") < 38)
})
