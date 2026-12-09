import assert from "node:assert/strict"
import { test } from "node:test"
import { wallpaperRippling, wallpaperShown } from "../../src/view/wallpaper.ts"
import { fixtureState } from "./fixture-state.ts"
import { hover, open } from "./helpers.ts"

const rowOf = (lines: string[], pattern: RegExp) => lines.findIndex((line) => pattern.test(line))

test("a tall overview fills its leftover rows with the pond, above github", () => {
  const app = open(fixtureState(), 200, 60)
  const lines = app.screen()
  const pond = rowOf(lines, /┤koi pond├/)
  assert.ok(pond > 0, "the koi pond box is drawn")
  assert.ok(pond < rowOf(lines, /github/), "github stays at the bottom")
  assert.match(lines[pond] ?? "", /auto · /)
  assert.equal(wallpaperShown(), true)
})

test("no leftover rows means no pond and nothing to animate", () => {
  const app = open(fixtureState(), 100, 30)
  assert.equal(rowOf(app.screen(), /koi pond/), -1)
  assert.equal(wallpaperShown(), false)
})

test("the axolotl scene and the none scene", () => {
  const state = fixtureState()
  state.config.wallpaper = { scene: "axolotl", mood: "rain" }
  const app = open(state, 200, 60)
  assert.ok(rowOf(app.screen(), /┤axolotl pond├.*rain/) > 0)
  state.config.wallpaper = { scene: "none", mood: "auto" }
  app.press("tab")
  app.press("shift+tab")
  assert.equal(rowOf(app.screen(), /pond/), -1)
  assert.equal(wallpaperShown(), false)
})

test("every scene paints its whole canvas at any size and hour", async () => {
  const { builtInScenes } = await import("../../src/wallpaper/scenes.ts")
  const { createCanvas } = await import("../../src/wallpaper/canvas.ts")
  for (const scene of builtInScenes) {
    for (const [width, height] of [[1, 1], [7, 3], [196, 40]] as const) {
      const canvas = createCanvas(width, height)
      for (const seconds of [0, 1.5, 3600]) scene.draw(canvas, seconds, { daylight: seconds > 100 ? 0 : 1, rain: 0, warmth: 0 })
      assert.equal(canvas.pixels.filter((pixel) => pixel === 0).length, 0, `${scene.id} ${width}×${height}`)
    }
  }
})

test("a wallpaper tick repaints only the pond and keeps the rest of the last frame", async () => {
  const { rowText } = await import("tui")
  const { drawApp } = await import("../../src/view/root.ts")
  const { invalidateStill, requestWallpaperFrame } = await import("../../src/view/still.ts")
  const state = fixtureState()
  const app = open(state, 200, 60)
  const screen = () => Array.from({ length: 60 }, (_, y) => rowText(app.frame.cells, y)).join("\n")
  drawApp(app.frame, state)
  assert.match(screen(), /23%/)
  if (state.system) state.system = { ...state.system, cpuTotal: 87 }
  requestWallpaperFrame()
  drawApp(app.frame, state)
  assert.match(screen(), /23%/, "the boxes come from the last full frame")
  assert.match(screen(), /koi pond/)
  assert.equal(wallpaperShown(), true)
  invalidateStill()
  requestWallpaperFrame()
  drawApp(app.frame, state)
  assert.match(screen(), /87%/, "new data draws a full frame")
})

test("the pond holds still while the menu is open", () => {
  const app = open(fixtureState(), 200, 60)
  app.press("m")
  assert.ok(rowOf(app.screen(), /koi pond/) > 0)
  assert.equal(wallpaperShown(), false)
})

test("a wallpaper that failed says why and stops animating", async () => {
  const { setCustomScenes } = await import("../../src/wallpaper/scenes.ts")
  const { guardScene } = await import("../../src/wallpaper/custom.ts")
  const guarded = guardScene({ id: "custom:bad", name: "bad", draw: () => { throw new Error("boom") } })
  setCustomScenes([guarded])
  const state = fixtureState()
  state.config.wallpaper.scene = "custom:bad"
  const app = open(state, 200, 60)
  app.press("tab")
  app.press("shift+tab")
  assert.match(app.screen().join("\n"), /bad stopped: boom/)
  assert.equal(wallpaperShown(), false)
  setCustomScenes([])
})

test("the menu freezes the pond without asking the scene to draw", async () => {
  const { setCustomScenes } = await import("../../src/wallpaper/scenes.ts")
  let draws = 0
  setCustomScenes([{ id: "custom:count", name: "count", draw: (canvas) => { draws++; canvas.fill(0x336699) } }])
  const state = fixtureState()
  state.config.wallpaper.scene = "custom:count"
  const app = open(state, 200, 60)
  app.press("m")
  const before = draws
  app.press("down")
  app.press("down")
  assert.equal(draws, before)
  assert.ok(rowOf(app.screen(), /┤count├/) > 0, "the frozen pond is still drawn under the menu")
  setCustomScenes([])
})

test("w turns the wallpaper off and back on to the same scene", () => {
  const state = fixtureState()
  state.config.wallpaper.scene = "axolotl"
  const app = open(state, 200, 60)
  app.press("w")
  assert.equal(state.config.wallpaper.scene, "none")
  assert.equal(rowOf(app.screen(), /axolotl pond/), -1)
  app.press("w")
  assert.equal(state.config.wallpaper.scene, "axolotl")
  assert.ok(rowOf(app.screen(), /┤axolotl pond├/) > 0)
})

test("w turns on the koi pond when hometop started with none", () => {
  const state = fixtureState()
  state.config.wallpaper.scene = "none"
  open(state, 200, 60).press("w")
  assert.equal(state.config.wallpaper.scene, "koi")
})

test("shift+w steps through the scenes and n through the moods", () => {
  const state = fixtureState()
  const app = open(state, 200, 60)
  app.press("W")
  assert.equal(state.config.wallpaper.scene, "axolotl")
  app.press("W")
  assert.equal(state.config.wallpaper.scene, "koi", "none is left to w")
  app.press("n")
  assert.equal(state.config.wallpaper.mood, "day")
  assert.match(app.screen().find((line) => line.includes("┤koi pond├")) ?? "", /day/)
})

test("the pond box shows its shortcuts as buttons, and they click", () => {
  const state = fixtureState()
  const app = open(state, 200, 60)
  const lines = app.screen()
  const top = rowOf(lines, /┤koi pond├/)
  for (const button of ["┤W scene├", "┤n mood├", "┤w hide├"]) assert.ok((lines[top] ?? "").includes(button), `${button} on the pond border`)
  app.click((lines[top] ?? "").indexOf("w hide") + 1, top)
  assert.equal(state.config.wallpaper.scene, "none")
})

test("the hint bar names the wallpaper key, so a hidden pond can come back", () => {
  const state = fixtureState()
  state.config.wallpaper.scene = "none"
  const lines = open(state, 200, 60).screen()
  assert.match(lines.at(-1) ?? "", /w wallpaper/)
})

function pondColors(app: ReturnType<typeof open>, top: number) {
  const colors: string[] = []
  for (let y = top + 2; y < top + 12; y++) for (let x = 60; x < 140; x++) colors.push(`${String(app.cell(x, y).fg)}/${String(app.cell(x, y).bg)}`)
  return colors.join(" ")
}

test("the pointer over other boxes leaves the pond still", () => {
  const state = fixtureState()
  const app = open(state, 200, 60)
  hover(app, 10, 3)
  hover(app, 20, 3)
  assert.equal(wallpaperRippling(), false)
})

test("clicking the pond drops a ripple that bends the water and speeds up the frames", () => {
  const state = fixtureState()
  const app = open(state, 200, 60)
  const top = rowOf(app.screen(), /┤koi pond├/)
  const calm = pondColors(app, top)
  assert.equal(wallpaperRippling(), false)
  app.click(100, top + 6)
  state.now += 150
  hover(app, 10, 3)
  assert.equal(wallpaperRippling(), true)
  assert.notEqual(pondColors(app, top), calm)
})

test("moving the pointer across the pond leaves a trail of ripples", () => {
  const state = fixtureState()
  const app = open(state, 200, 60)
  const top = rowOf(app.screen(), /┤koi pond├/)
  hover(app, 90, top + 5)
  hover(app, 96, top + 5)
  assert.equal(wallpaperRippling(), true)
})

