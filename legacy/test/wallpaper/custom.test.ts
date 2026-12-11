import assert from "node:assert/strict"
import { mkdtempSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { test } from "node:test"
import { wallpapersDir } from "../../src/core/config.ts"
import { createCanvas } from "../../src/wallpaper/canvas.ts"
import { guardScene, loadCustomScenes } from "../../src/wallpaper/custom.ts"
import type { Scene } from "../../src/wallpaper/scenes.ts"

const mood = { daylight: 1, rain: 0, warmth: 0 }

test("scripts that export draw become scenes; others are left out", async () => {
  const dir = mkdtempSync(join(tmpdir(), "hometop-wallpapers-"))
  writeFileSync(join(dir, "lava.js"), 'export const name = "Lava lamp"\nexport function draw(canvas) { canvas.fill(0xff3300) }\n')
  writeFileSync(join(dir, "plain.mjs"), "export function draw(canvas) { canvas.fill(0x0000ff) }\n")
  writeFileSync(join(dir, "nodraw.js"), "export const x = 1\n")
  writeFileSync(join(dir, "broken.js"), "export function draw( {\n")
  writeFileSync(join(dir, "notes.txt"), "not a script")
  const scenes = await loadCustomScenes(dir)
  assert.deepEqual(scenes.map((scene) => [scene.id, scene.name]), [["custom:lava", "Lava lamp"], ["custom:plain", "plain"]])
  const canvas = createCanvas(2, 2)
  scenes[0]?.draw(canvas, 0, mood)
  assert.equal(canvas.get(1, 1), 0xff3300)
})

test("a missing wallpapers folder gives no scenes", async () => {
  assert.deepEqual(await loadCustomScenes(join(tmpdir(), "hometop-no-such-folder")), [])
})

test("a scene that throws is turned off with its message", () => {
  let calls = 0
  const scene: Scene = { id: "custom:bad", name: "bad", draw: () => { calls++; throw new TypeError("canvas.paint is not a function") } }
  const guarded = guardScene(scene)
  guarded.draw(createCanvas(1, 1), 0, mood)
  guarded.draw(createCanvas(1, 1), 0, mood)
  assert.equal(calls, 1)
  assert.match(guarded.failure ?? "", /bad stopped: canvas.paint is not a function/)
})

test("a scene that averages over 25 ms a frame is turned off", () => {
  let now = 0
  const scene: Scene = { id: "custom:slow", name: "slow", draw: () => { now += 40 } }
  const guarded = guardScene(scene, { clock: () => now })
  for (let frame = 0; frame < 30; frame++) guarded.draw(createCanvas(1, 1), 0, mood)
  assert.match(guarded.failure ?? "", /slow stopped: too slow \(40 ms a frame\)/)
})

test("wallpapers live beside the config", () => {
  assert.equal(wallpapersDir({ home: "/home/me", vars: {} } as never), "/home/me/.config/hometop/wallpapers")
})

test("an async draw is turned off instead of crashing hometop when it rejects", async () => {
  const scene: Scene = { id: "custom:later", name: "later", draw: (async () => { throw new Error("nope") }) as unknown as Scene["draw"] }
  const guarded = guardScene(scene)
  guarded.draw(createCanvas(1, 1), 0, mood)
  await new Promise((resolve) => setTimeout(resolve, 10))
  assert.match(guarded.failure ?? "", /later stopped: draw must not be async/)
})

test("one frame over a quarter second turns a scene off at once", () => {
  let now = 0
  const scene: Scene = { id: "custom:stall", name: "stall", draw: () => { now += 400 } }
  const guarded = guardScene(scene, { clock: () => now })
  guarded.draw(createCanvas(1, 1), 0, mood)
  assert.match(guarded.failure ?? "", /stall stopped: too slow \(400 ms a frame\)/)
})

test("a scene stays off when the folder is scanned again", () => {
  const failures = new Map<string, string>()
  const scene = { id: "custom:bad", name: "bad", version: 7, draw: () => { throw new Error("boom") } }
  guardScene(scene, { failures }).draw(createCanvas(1, 1), 0, mood)
  assert.match(guardScene(scene, { failures }).failure ?? "", /bad stopped: boom/)
  assert.equal(guardScene({ ...scene, version: 8 }, { failures }).failure, null, "an edited script gets another try")
})

test("a script that hangs while loading is skipped and the others still load", async () => {
  const dir = mkdtempSync(join(tmpdir(), "hometop-wallpapers-"))
  writeFileSync(join(dir, "a-good.js"), "export function draw(canvas) { canvas.fill(1) }\n")
  writeFileSync(join(dir, "b-spin.js"), "while (true) {}\nexport function draw() {}\n")
  writeFileSync(join(dir, "c-wait.js"), "await new Promise(() => {})\nexport function draw() {}\n")
  const started = Date.now()
  const scenes = await loadCustomScenes(dir, { loadTimeoutMs: 500 })
  assert.deepEqual(scenes.map((scene) => scene.id), ["custom:a-good"])
  assert.ok(Date.now() - started < 3000)
})
