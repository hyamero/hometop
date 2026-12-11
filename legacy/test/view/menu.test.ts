import assert from "node:assert/strict"
import { test } from "node:test"
import { fixtureState } from "./fixture-state.ts"
import { optionRows } from "../../src/menu.ts"
import { styleColors } from "../../src/view/dim.ts"
import { hover, open, screenText } from "./helpers.ts"

test("m opens the menu and o opens its options", () => {
  const state = fixtureState()
  const app = open(state)
  app.press("m")
  const menu = screenText(app)
  for (const item of ["Options", "Help", "Quit"]) assert.match(menu, new RegExp(item))
  app.press("o")
  assert.equal(state.menu?.page, "options")
  assert.match(screenText(app), /Codex/)
  assert.match(screenText(app), /Update interval/)
})

test("unticking a tool hides it everywhere once the menu closes", () => {
  const state = fixtureState()
  const app = open(state, 120, 40)
  assert.match(screenText(app), /Codex/)
  app.press("m")
  app.press("o")
  const codexRow = state.detected.indexOf("codex")
  for (let step = 0; step < codexRow; step++) app.press("down")
  app.press("enter")
  assert.deepEqual(state.config.untickedTools, ["codex"])
  assert.match(screenText(app), /☐ Codex/)
  app.press("escape")
  app.press("escape")
  assert.equal(state.menu, null)
  assert.doesNotMatch(screenText(app), /Codex/)
})

test("? opens the help page with every key", () => {
  const state = fixtureState()
  const app = open(state)
  app.press("?")
  const screen = screenText(app)
  assert.match(screen, /Hide or show a box/)
  assert.match(screen, /Change the process sort/)
  assert.match(screen, /⋯/)
})

test("keys go to the menu, not the boxes beneath it", () => {
  const state = fixtureState()
  const app = open(state)
  app.press("m")
  app.press("2")
  app.press("tab")
  assert.deepEqual(state.config.hidden.overview, [])
  assert.equal(state.tab, 0)
})

test("the interval row cycles with left and right", () => {
  const state = fixtureState()
  const app = open(state)
  app.press("m")
  app.press("o")
  for (let step = 0; step < state.detected.length + 1; step++) app.press("down")
  assert.match(screenText(app), /Update interval/)
  app.press("right")
  assert.equal(state.config.intervalMs, 5000)
  app.press("right")
  assert.equal(state.config.intervalMs, 1000)
  app.press("left")
  assert.equal(state.config.intervalMs, 5000)
})

test("q in the menu quits", () => {
  const state = fixtureState()
  const app = open(state)
  app.press("m")
  app.press("q")
  assert.equal(state.quitting, true)
})

test("escape steps back from a page to the menu, then closes it", () => {
  const state = fixtureState()
  const app = open(state)
  app.press("m")
  app.press("h")
  assert.equal(state.menu?.page, "help")
  app.press("escape")
  assert.equal(state.menu?.page, "main")
  app.press("escape")
  assert.equal(state.menu, null)
})

test("space ticks a tool again", () => {
  const state = fixtureState()
  state.config.untickedTools = ["claude"]
  const app = open(state)
  app.press("m")
  app.press("o")
  app.press("space")
  assert.deepEqual(state.config.untickedTools, [])
})

test("hovering a chart under the open menu draws no tip over it", () => {
  const state = fixtureState()
  state.tab = 2
  const app = open(state, 120, 40)
  app.press("m")
  hover(app, 80, 20)
  assert.doesNotMatch(screenText(app), /total/)
})

test("m closes the menu from any page", () => {
  const state = fixtureState()
  const app = open(state)
  app.press("m")
  app.press("h")
  app.press("m")
  assert.equal(state.menu, null)
})

test("the temperature tick follows the machine until the user picks", () => {
  const state = fixtureState()
  state.tempsReadable = true
  const app = open(state)
  app.press("m")
  app.press("o")
  assert.match(screenText(app), /✓ Show temperatures/)
  for (let step = 0; step < state.detected.length; step++) app.press("down")
  app.press("enter")
  assert.equal(state.config.temps, false)
  assert.match(screenText(app), /☐ Show temperatures/)
})

const brightness = (color: number) => ((color >> 16) & 255) + ((color >> 8) & 255) + (color & 255)

test("the menu sits in the upper third of the screen", () => {
  const state = fixtureState()
  const app = open(state, 100, 40)
  app.press("m")
  const lines = app.screen()
  const top = lines.findIndex((line) => line.indexOf("╭─┤menu├") > 0)
  const bottom = lines.findLastIndex((line) => line.includes("esc close"))
  const boxRows = bottom - top + 1
  assert.ok(top <= Math.floor((40 - boxRows) / 3), `menu top ${top} should be in the upper third`)
  assert.ok(top >= 1)
})

test("the menu dims the dashboard behind it", () => {
  const state = fixtureState()
  const app = open(state, 100, 40)
  const at = 2 * 100 + 4
  const before = styleColors(app.frame.styles, app.frame.cells.styles[at] ?? 0)
  app.press("m")
  const after = styleColors(app.frame.styles, app.frame.cells.styles[at] ?? 0)
  assert.ok(brightness(after.fg) < brightness(before.fg), "text behind the menu is darker")
  assert.ok(brightness(after.fg) > 0, "text behind the menu is still visible")
})

function openWallpaperRow(app: ReturnType<typeof open>, state: ReturnType<typeof fixtureState>, label: string) {
  app.press("m")
  app.press("o")
  const rows = optionRows(state)
  const index = rows.findIndex((row) => row.label === label)
  for (let step = 0; step < index; step++) app.press("down")
}

test("the options list the wallpaper scene, fish and mood", () => {
  const state = fixtureState()
  const app = open(state, 100, 40)
  app.press("m")
  app.press("o")
  const screen = screenText(app)
  assert.match(screen, /Wallpaper/)
  assert.match(screen, /Scene +◂ Nebula ▸/)
  assert.match(screen, /Fish +◂ Auto ▸/)
  assert.match(screen, /Mood +◂ Auto ▸/)
})

test("on a pond the fish row names the pond's own fish", () => {
  const state = fixtureState()
  state.config.wallpaper.scene = "lily"
  const app = open(state, 100, 40)
  app.press("m")
  app.press("o")
  const screen = screenText(app)
  assert.match(screen, /Scene +◂ Lily cover ▸/)
  assert.match(screen, /Fish +◂ Auto · koi ▸/)
})

test("left and right step through the scenes and wrap", () => {
  const state = fixtureState()
  const app = open(state, 100, 40)
  openWallpaperRow(app, state, "Scene")
  app.press("right")
  assert.equal(state.config.wallpaper.scene, "ridgeline")
  app.press("left")
  app.press("left")
  assert.equal(state.config.wallpaper.scene, "none")
  assert.match(screenText(app), /◂ None ▸/)
  app.press("left")
  assert.equal(state.config.wallpaper.scene, "maple")
})

test("the fish row steps through every fish, auto included", () => {
  const state = fixtureState()
  const app = open(state, 100, 40)
  openWallpaperRow(app, state, "Fish")
  app.press("right")
  assert.equal(state.config.wallpaper.fish, "koi")
  assert.match(screenText(app), /Fish +◂ Koi ▸/)
  app.press("right")
  assert.equal(state.config.wallpaper.fish, "goldfish")
  app.press("left")
  app.press("left")
  app.press("left")
  assert.equal(state.config.wallpaper.fish, "mixed")
})

test("the mood steps auto, day, night, rain", () => {
  const state = fixtureState()
  const app = open(state, 100, 40)
  openWallpaperRow(app, state, "Mood")
  const seen = [1, 2, 3, 4].map(() => {
    app.press("right")
    return state.config.wallpaper.mood
  })
  assert.deepEqual(seen, ["day", "night", "rain", "auto"])
})

test("a short terminal scrolls the options to keep the chosen row in view", () => {
  const state = fixtureState()
  const app = open(state, 60, 16)
  openWallpaperRow(app, state, "Mood")
  assert.match(screenText(app), /Mood +◂ Auto ▸/)
})
