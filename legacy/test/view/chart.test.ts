import assert from "node:assert/strict"
import { test } from "node:test"
import { niceCeiling, resample } from "../../src/view/chart.ts"
import { fixtureState } from "./fixture-state.ts"
import { hover, open, screenText } from "./helpers.ts"

test("niceCeiling rounds up to 1, 2, 2.5 or 5 times a power of ten", () => {
  assert.equal(niceCeiling(0), 1)
  assert.equal(niceCeiling(7), 10)
  assert.equal(niceCeiling(1.7e6), 2e6)
  assert.equal(niceCeiling(2.2e3), 2.5e3)
  assert.equal(niceCeiling(41), 50)
})

test("resample stretches or squeezes values to a width", () => {
  assert.deepEqual(resample([0, 10], 5), [0, 2.5, 5, 7.5, 10])
  assert.deepEqual(resample([0, 5, 10, 5, 0], 3), [0, 10, 0])
  assert.deepEqual(resample([4], 3), [4, 4, 4])
})

function chartPlot(app: ReturnType<typeof open>, title: string) {
  const lines = app.screen()
  const top = lines.findIndex((line) => line.includes(title))
  assert.ok(top >= 0, `no ${title}`)
  const right = (lines[top] ?? "").lastIndexOf("╮")
  return { top, right }
}

test("spare overview rows hold a daily token chart with axes and a legend", () => {
  const app = open(fixtureState(), 160, 50)
  const screen = screenText(app)
  assert.match(screen, /tokens · per day/)
  assert.match(screen, /● Claude +● Codex/)
  assert.match(screen, /today/)
  assert.match(screen, /\d+(\.\d+)?M ┤|\d+(\.\d+)?M │|\d+(\.\d+)?M /)
})

test("hovering the token chart shows that day's tokens per tool", () => {
  const app = open(fixtureState(), 160, 50)
  const { top, right } = chartPlot(app, "tokens · per day")
  hover(app, right - 2, top + 4)
  const screen = screenText(app)
  assert.match(screen, /9 Dec 2026/)
  assert.match(screen, /● Claude\s+1\.7M/)
  assert.match(screen, /total\s+2\.0M · \$/)
})

test("charts draw their series in braille dots, not blocks", () => {
  const lines = open(fixtureState(), 160, 50).screen()
  const top = lines.findIndex((line) => line.includes("tokens · per day"))
  const chart = lines.slice(top + 1, top + 11).join("\n")
  assert.match(chart, /[\u2801-\u28ff]/)
  assert.doesNotMatch(chart, /[▀▁▂▃▄▅▆▇█]/)
})

test("a half-full series fills the lower half with dots that brighten toward the top", async () => {
  const { createTestApp } = await import("tui")
  const { plotChart } = await import("../../src/view/chart.ts")
  const { inksFor } = await import("../../src/view/palette.ts")
  const { beginPixels } = await import("../../src/view/pixels.ts")
  const app = createTestApp({
    columns: 30,
    rows: 9,
    view: (frame) => {
      beginPixels(frame)
      const spec = { series: [{ name: "a", color: 0x52a8ff, values: Array(20).fill(50) }], ceiling: 100, format: (v: number) => `${v}`, pointLabel: () => "", axis: [] }
      plotChart(frame, frame.rect, spec, inksFor(frame))
    },
  })
  const plotRows = app.screen().slice(0, 8).map((line) => line.slice(5))
  for (const row of plotRows.slice(4)) assert.match(row, /^⣿+$/, `filled: ${row}`)
  for (const row of plotRows.slice(0, 4)) assert.doesNotMatch(row, /[\u2801-\u28ff]/, `empty: ${row}`)
  assert.match(plotRows[0] ?? "", /·/)
  const brightness = (y: number) => {
    const color = Number.parseInt(String(app.cell(10, y).fg).slice(1), 16)
    return (color >> 16) + ((color >> 8) & 255) + (color & 255)
  }
  assert.ok(brightness(4) > brightness(7), "the top row of dots is brighter than the floor")
})

test("the system tab network chart labels its axis in bytes per second", () => {
  const state = fixtureState()
  state.tab = 1
  assert.match(screenText(open(state, 120, 40)), /\d+(\.\d)?[KM]\/s/)
})

test("hovering the cpu chart shows the sample's time and value", () => {
  const state = fixtureState()
  state.tab = 1
  const app = open(state, 120, 40)
  const at = app.find("¹cpu")
  assert.ok(at)
  hover(app, at.x + 30, at.y + 2)
  assert.match(screenText(app), /\d\d:\d\d:\d\d[\s\S]*● CPU\s+\d+%/)
})

test("a short chart labels each axis row once", () => {
  const state = fixtureState()
  state.tab = 1
  const screen = screenText(open(state, 100, 24))
  assert.doesNotMatch(screen, /175%/)
  assert.match(screen, /100%/)
})

test("a shorter series lines up with the others at the newest sample", () => {
  const state = fixtureState()
  state.tab = 1
  state.gpuHistory = Array(110).fill(60)
  const app = open(state, 120, 40)
  const lines = app.screen()
  const top = lines.findIndex((line) => line.includes("¹cpu"))
  const plotRow = lines[top + 4] ?? ""
  const newest = plotRow.search(/⣿(?=[^⣿]*$)/)
  hover(app, newest, top + 4)
  assert.match(screenText(app), /● GPU\s+60%/)
})

test("the legend never covers a chart's title", () => {
  const state = fixtureState()
  state.tab = 1
  assert.match(screenText(open(state, 90, 18)), /¹cpu/)
})
