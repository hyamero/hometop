import assert from "node:assert/strict"
import { test } from "node:test"
import { createTestApp } from "tui"
import { drawBoxFrame, superscript } from "../../src/view/frame.ts"
import { drawHintBar } from "../../src/view/hints.ts"
import { inksFor } from "../../src/view/palette.ts"
import { fixtureState } from "./fixture-state.ts"
import { open } from "./helpers.ts"

test("superscript writes box numbers raised", () => {
  assert.equal(superscript(12), "¹²")
})

test("a box title shows its raised number, name, buttons with coloured hotkeys, and a right label", () => {
  let pressed = 0
  const app = createTestApp({
    columns: 50,
    rows: 4,
    mouse: true,
    view: (frame) => {
      drawBoxFrame(frame, frame.rect, { number: 1, name: "mac", buttons: [{ label: "menu", hotkey: "m", onPress: () => pressed++ }], right: "up 7d" }, inksFor(frame))
    },
  })
  const top = app.screen()[0] ?? ""
  assert.match(top, /^╭─┤¹mac├─┤menu├─+┤up 7d├─╮$/)
  const m = top.indexOf("menu")
  const hotkey = app.cell(m, 0)
  const rest = app.cell(m + 1, 0)
  assert.notDeepEqual(hotkey.fg, rest.fg)
})

test("the hint bar strikes through hidden boxes and marks dropped ones", () => {
  const state = fixtureState()
  state.config.hidden.overview = ["tokens"]
  const app = createTestApp({
    columns: 100,
    rows: 1,
    view: (frame) => drawHintBar(frame, frame.rect, state, ["github"], inksFor(frame)),
  })
  const line = app.screen()[0] ?? ""
  assert.match(line, /¹mac {2}²ai {2}³tokens {2}⁴github⋯/)
  assert.match(line, /m menu {2}\? help {2}tab next {2}w wallpaper {2}q quit/)
  const tokens = line.indexOf("tokens")
  assert.equal(app.cell(tokens, 0).strikethrough, true)
  assert.equal(app.cell(line.indexOf("mac"), 0).strikethrough, false)
})

test("the hint bar drops its key hints before its box list when narrow", () => {
  const state = fixtureState()
  const app = createTestApp({ columns: 40, rows: 1, view: (frame) => drawHintBar(frame, frame.rect, state, [], inksFor(frame)) })
  const line = app.screen()[0] ?? ""
  assert.match(line, /¹mac {2}²ai {2}³tokens {2}⁴github/)
  assert.doesNotMatch(line, /quit/)
})

test("clicking a hint bar entry toggles its box", () => {
  const state = fixtureState()
  const app = open(state)
  const lines = app.screen()
  const row = lines.length - 1
  const column = (lines[row] ?? "").indexOf("²ai")
  assert.ok(column >= 0, lines[row])
  app.click(column + 1, row)
  assert.deepEqual(state.config.hidden.overview, ["ai"])
})

test("a screen too small to draw keeps no clickable boxes from the last frame", () => {
  const state = fixtureState()
  const app = open(state, 80, 24)
  const hintRow = app.screen().length - 1
  const at = (app.screen()[hintRow] ?? "").indexOf("²ai")
  app.resize(50, 24)
  app.click(at, hintRow)
  assert.deepEqual(state.config.hidden.overview, [])
})
