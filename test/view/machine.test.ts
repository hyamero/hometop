import assert from "node:assert/strict"
import { test } from "node:test"
import { fixtureState } from "./fixture-state.ts"
import { hover, open, screenText } from "./helpers.ts"

const rowOf = (lines: string[], label: string) => lines.find((line) => new RegExp(`(│ |  )${label} +[⠶↓]`).test(line)) ?? ""

test("the overview shows cpu, gpu, memory, network and disk in one compact panel", () => {
  const lines = open(fixtureState(), 120, 40).screen()
  const screen = lines.join("\n")
  assert.match(screen, /¹mac/)
  assert.match(screen, /BAT▾ 84% · up 7d 4h/)
  assert.match(rowOf(lines, "CPU"), /23%/)
  assert.match(rowOf(lines, "GPU"), /62%/)
  assert.match(rowOf(lines, "MEM"), /14\.2\/32G/)
  assert.doesNotMatch(rowOf(lines, "MEM"), /normal/, "pressure only shows as colour, and only when it is up")
  assert.match(rowOf(lines, "NET"), /↓ ?1\.2M\/s.*↑ ?80K\/s/)
  assert.match(rowOf(lines, "DISK"), /61%/)
})

test("the compact panel replaces the big cpu and network graphs", () => {
  const screen = screenText(open(fixtureState(), 120, 40))
  assert.doesNotMatch(screen, /¹cpu|³net/)
})

test("the panel has no gpu row when the gpu is unknown", () => {
  const state = fixtureState()
  if (state.system) state.system.gpu = null
  assert.equal(rowOf(open(state, 120, 40).screen(), "GPU"), "")
})

test("the 80×24 overview keeps cpu, memory and network in the panel", () => {
  const lines = open(fixtureState()).screen()
  for (const label of ["CPU", "MEM", "NET"]) assert.notEqual(rowOf(lines, label), "", label)
})

test("machine rows show no hover tip and draw their history in braille dots", () => {
  const app = open(fixtureState(), 120, 40)
  const before = screenText(app)
  const at = app.find("MEM")
  assert.ok(at)
  hover(app, at.x + 10, at.y)
  assert.equal(screenText(app), before)
  const lines = app.screen()
  const macBox = lines.slice(1, lines.findIndex((line) => line.includes("²ai")))
  assert.match(macBox.join("\n"), /[\u2801-\u28ff]/)
})

test("a dotted meter fills its share with a green to red gradient", async () => {
  const { createTestApp } = await import("tui")
  const { dotMeter } = await import("../../src/view/widgets.ts")
  const { inksFor } = await import("../../src/view/palette.ts")
  const { styleColors } = await import("../../src/view/dim.ts")
  const app = createTestApp({ columns: 10, rows: 1, view: (frame) => dotMeter(frame, { x: 0, y: 0, columns: 10, rows: 1 }, 0.5, inksFor(frame)) })
  assert.equal(app.screen()[0], "⠶⠶⠶⠶⠶⠶⠶⠶⠶⠶", "half-height braille dots stay dotted in every font")
  const fg = (x: number) => styleColors(app.frame.styles, app.frame.cells.styles[x] ?? 0).fg
  const red = (color: number) => (color >> 16) & 255
  const green = (color: number) => (color >> 8) & 255
  assert.ok(green(fg(0)) > red(fg(0)), "the first cell is green")
  assert.ok(red(fg(4)) > red(fg(0)), "the fifth cell has warmed toward amber")
  assert.ok(fg(5) === fg(9), "empty cells share the track colour")
  assert.notEqual(fg(4), fg(5))
})

test("temperatures run from blue when cool to red when hot", async () => {
  const { tempColor } = await import("../../src/view/widgets.ts")
  const { BLUE, RED } = await import("../../src/view/palette.ts")
  assert.equal(tempColor(30), BLUE)
  assert.equal(tempColor(95), RED)
  const warm = tempColor(70)
  assert.ok(((warm >> 16) & 255) > ((BLUE >> 16) & 255))
})

test("mac rows end with the value and temperature, with no history beside them", () => {
  const lines = open(fixtureState(), 120, 40).screen()
  for (const label of ["CPU", "GPU", "MEM", "NET"]) {
    const afterLabel = rowOf(lines, label).replace(/^.*?(CPU|GPU|MEM|NET) +/, "")
    assert.doesNotMatch(afterLabel.replace(/^[⠶]+/, ""), /[⠁-⣿]/, `${label} has no history dots`)
  }
})

test("mac rows sit on consecutive lines, centred in the box beside the name", () => {
  const lines = open(fixtureState(), 200, 50).screen()
  const at = ["CPU", "GPU", "MEM", "NET", "DISK"].map((label) => lines.indexOf(rowOf(lines, label)))
  assert.deepEqual(at, at.map((_, index) => (at[0] ?? 0) + index), `rows at ${at.join(", ")}`)
  const top = lines.findIndex((line) => line.includes("┤¹mac├"))
  const bottom = lines.findIndex((line, index) => index > top && line.startsWith(" ╰"))
  const above = (at[0] ?? 0) - top - 1
  const below = bottom - (at[4] ?? 0) - 1
  assert.ok(Math.abs(above - below) <= 1, `${above} lines above the rows, ${below} below`)
})

test("each value sits one space after its meter", () => {
  const lines = open(fixtureState(), 120, 40).screen()
  assert.match(rowOf(lines, "MEM"), /⠶ 14\.2\/32G/)
})
