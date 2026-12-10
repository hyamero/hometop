import assert from "node:assert/strict"
import { test } from "node:test"
import { wallpaperBusy, wallpaperDelayMs, wallpaperIdle, wallpaperShown } from "../../src/view/wallpaper.ts"
import { fixtureState } from "./fixture-state.ts"
import { hover, open } from "./helpers.ts"

const rowOf = (lines: string[], pattern: RegExp) => lines.findIndex((line) => pattern.test(line))

test("a tall overview fills its leftover rows with the wallpaper, above github", () => {
  const app = open(fixtureState(), 200, 60)
  const lines = app.screen()
  const pond = rowOf(lines, /nebula├/)
  assert.ok(pond > 0, "the nebula box is drawn")
  assert.ok(pond < rowOf(lines, /github/), "github stays at the bottom")
  assert.match(lines[pond] ?? "", /auto · /)
  assert.equal(wallpaperShown(), true)
})

test("no leftover rows means no wallpaper and nothing to animate", () => {
  const app = open(fixtureState(), 100, 30)
  assert.equal(rowOf(app.screen(), /nebula/), -1)
  assert.equal(wallpaperShown(), false)
})

test("another place, and the none scene", () => {
  const state = fixtureState()
  state.config.wallpaper = { scene: "maple", fish: "auto", mood: "rain" }
  const app = open(state, 200, 60)
  assert.ok(rowOf(app.screen(), /maple bridge · ducks├.*rain/) > 0)
  state.config.wallpaper = { scene: "none", fish: "auto", mood: "auto" }
  app.press("tab")
  app.press("shift+tab")
  assert.equal(rowOf(app.screen(), /pond/), -1)
  assert.equal(wallpaperShown(), false)
})

test("rain falls as snow on the ridgeline, and the border says so", () => {
  const state = fixtureState()
  state.config.wallpaper = { scene: "ridgeline", fish: "auto", mood: "rain" }
  const app = open(state, 200, 60)
  assert.ok(rowOf(app.screen(), /ridgeline├.*snow├/) > 0)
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
  assert.match(screen(), /nebula/)
  assert.equal(wallpaperShown(), true)
  invalidateStill()
  requestWallpaperFrame()
  drawApp(app.frame, state)
  assert.match(screen(), /87%/, "new data draws a full frame")
})

test("the pond holds still while the menu is open", () => {
  const app = open(fixtureState(), 200, 60)
  app.press("m")
  assert.ok(rowOf(app.screen(), /nebula/) > 0)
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
  assert.ok(rowOf(app.screen(), /count├/) > 0, "the frozen pond is still drawn under the menu")
  setCustomScenes([])
})

test("the pond is box 5 on the overview: its number hides it and shows it again", () => {
  const state = fixtureState()
  const app = open(state, 200, 60)
  assert.ok(rowOf(app.screen(), /┤⁵nebula├/) > 0)
  app.press("5")
  assert.deepEqual(state.config.hidden.overview, ["wallpaper"])
  assert.equal(rowOf(app.screen(), /nebula/), -1)
  assert.match(app.screen().at(-1) ?? "", /⁵wallpaper/)
  app.press("5")
  assert.ok(rowOf(app.screen(), /┤⁵nebula├/) > 0)
  assert.equal(state.config.wallpaper.scene, "nebula", "hiding keeps the scene")
})

test("c steps through the scenes and d through the moods, and a pond border shows them with the fish", () => {
  const state = fixtureState()
  state.config.wallpaper.scene = "lily"
  const app = open(state, 200, 60)
  const border = () => app.screen()[rowOf(app.screen(), /┤scene├/)] ?? ""
  assert.match(border(), /lily cover · koi├─┤scene├─┤fish├─┤mood├/)
  app.press("c")
  assert.equal(state.config.wallpaper.scene, "shallows")
  for (let step = 0; step < 6; step++) app.press("c")
  assert.equal(state.config.wallpaper.scene, "lily", "none is left to hiding the box")
  app.press("d")
  assert.equal(state.config.wallpaper.mood, "day")
  assert.match(border(), /day├/)
  app.click(border().indexOf("scene") + 1, rowOf(app.screen(), /┤scene├/))
  assert.equal(state.config.wallpaper.scene, "shallows")
  app.press("c")
  app.press("c")
  assert.match(border(), /nebula├─┤scene├─┤mood├/, "a scene with no pond has no fish to step")
})

test("f steps the fish, and every press changes what swims", () => {
  const state = fixtureState()
  state.config.wallpaper.scene = "lily"
  const app = open(state, 200, 60)
  const shown = () => /lily cover · ([a-z]+)├/.exec(app.screen().join("\n"))?.[1]
  const seen = Array.from({ length: 9 }, () => {
    app.press("f")
    return shown()
  })
  assert.deepEqual(seen, ["goldfish", "medaka", "turtles", "frogs", "catfish", "ducks", "axolotls", "mixed", "koi"])
  assert.equal(state.config.wallpaper.fish, "auto", "the place's own fish comes back as auto")
})

test("a chosen fish follows from pond to pond; auto lets each pond pick", () => {
  const state = fixtureState()
  state.config.wallpaper.scene = "lily"
  const app = open(state, 200, 60)
  app.press("c")
  assert.ok(rowOf(app.screen(), /clear shallows · mixed├/) > 0)
  app.press("c")
  assert.ok(rowOf(app.screen(), /maple bridge · ducks├/) > 0)
  app.press("f")
  const chosen = state.config.wallpaper.fish
  assert.notEqual(chosen, "auto")
  for (let step = 0; step < 5; step++) app.press("c")
  assert.ok(rowOf(app.screen(), new RegExp(`lily cover · ${chosen}├`)) > 0)
})

test("a wallpaper script has no fish to step", async () => {
  const { setCustomScenes } = await import("../../src/wallpaper/scenes.ts")
  setCustomScenes([{ id: "custom:plain", name: "plain", draw: (canvas) => canvas.fill(0x336699) }])
  const state = fixtureState()
  state.config.wallpaper.scene = "custom:plain"
  const app = open(state, 200, 60)
  const border = app.screen()[rowOf(app.screen(), /plain├/)] ?? ""
  assert.match(border, /┤⁵plain├─┤scene├─┤mood├/)
  app.press("f")
  assert.equal(state.config.wallpaper.fish, "auto")
  setCustomScenes([])
})

test("with no scene there is no wallpaper number in the hint bar", () => {
  const state = fixtureState()
  state.config.wallpaper.scene = "none"
  assert.doesNotMatch(open(state, 200, 60).screen().at(-1) ?? "", /wallpaper/)
})

function pondColors(app: ReturnType<typeof open>, top: number) {
  const colors: string[] = []
  for (let y = top + 2; y < top + 12; y++) for (let x = 60; x < 140; x++) colors.push(`${String(app.cell(x, y).fg)}/${String(app.cell(x, y).bg)}`)
  return colors.join(" ")
}

test("the pointer over other boxes leaves the pond still", () => {
  const state = fixtureState()
  state.config.wallpaper.scene = "lily"
  const app = open(state, 200, 60)
  hover(app, 10, 3)
  hover(app, 20, 3)
  assert.equal(wallpaperBusy(), false)
})

test("clicking the pond drops a ripple that bends the water and speeds up the frames", () => {
  const state = fixtureState()
  state.config.wallpaper.scene = "lily"
  const app = open(state, 200, 60)
  const top = rowOf(app.screen(), /lily cover · koi├/)
  const calm = pondColors(app, top)
  assert.equal(wallpaperBusy(), false)
  app.click(100, top + 6)
  state.now += 150
  hover(app, 10, 3)
  assert.equal(wallpaperBusy(), true)
  assert.notEqual(pondColors(app, top), calm)
})

test("moving the pointer across the pond leaves a trail of ripples", () => {
  const state = fixtureState()
  state.config.wallpaper.scene = "lily"
  const app = open(state, 200, 60)
  const top = rowOf(app.screen(), /lily cover · koi├/)
  hover(app, 90, top + 5)
  hover(app, 96, top + 5)
  assert.equal(wallpaperBusy(), true)
})


test("clicking the bank leaves the pond still; clicking the water ripples it", () => {
  const state = fixtureState()
  state.config.wallpaper.scene = "maple"
  const app = open(state, 200, 60)
  const top = rowOf(app.screen(), /maple bridge · ducks├/)
  app.click(100, top + 1)
  assert.equal(wallpaperBusy(), false, "the top bank")
  app.click(100, top + 8)
  assert.equal(wallpaperBusy(), true, "the middle of the pond")
})

test("the wallpaper runs at 8 fps, 30 while a click plays out, and 1 after five idle minutes", () => {
  const minute = 60_000
  assert.equal(wallpaperDelayMs({ idleMs: 0, busy: false }), 125)
  assert.equal(Math.round(wallpaperDelayMs({ idleMs: 0, busy: true })), 33)
  assert.equal(wallpaperDelayMs({ idleMs: 5 * minute - 1, busy: false }), 125)
  assert.equal(wallpaperDelayMs({ idleMs: 5 * minute, busy: false }), 1000)
})

test("a scene with its own pace keeps it, until a click or five idle minutes", () => {
  assert.equal(Math.round(wallpaperDelayMs({ idleMs: 0, busy: false, calm: 3 })), 333)
  assert.equal(Math.round(wallpaperDelayMs({ idleMs: 0, busy: true, calm: 3 })), 33)
  assert.equal(wallpaperDelayMs({ idleMs: 5 * 60_000, busy: false, calm: 3 }), 1000)
})

test("clicking the nebula flares a star and speeds up the frames until it fades", () => {
  const state = fixtureState()
  const app = open(state, 200, 60)
  const top = rowOf(app.screen(), /nebula├/)
  const calm = pondColors(app, top)
  assert.equal(wallpaperBusy(), false)
  app.click(100, top + 6)
  state.now += 300
  hover(app, 10, 3)
  assert.equal(wallpaperBusy(), true)
  assert.notEqual(pondColors(app, top), calm)
  state.now += 5000
  hover(app, 12, 3)
  assert.equal(wallpaperBusy(), false)
})

test("the pond counts as idle from five minutes without input", () => {
  assert.equal(wallpaperIdle(5 * 60_000 - 1), false)
  assert.equal(wallpaperIdle(5 * 60_000), true)
})
