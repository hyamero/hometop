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
  const guarded = guardScene(scene, () => now)
  for (let frame = 0; frame < 30; frame++) guarded.draw(createCanvas(1, 1), 0, mood)
  assert.match(guarded.failure ?? "", /slow stopped: too slow \(40 ms a frame\)/)
})

test("wallpapers live beside the config", () => {
  assert.equal(wallpapersDir({ home: "/home/me", vars: {} } as never), "/home/me/.config/hometop/wallpapers")
})
