import assert from "node:assert/strict"
import { test } from "node:test"
import { createCanvas, grade } from "../../src/wallpaper/canvas.ts"

const channels = (color: number) => [(color >> 16) & 255, (color >> 8) & 255, color & 255] as const

test("set ignores pixels outside the canvas", () => {
  const canvas = createCanvas(4, 4)
  canvas.set(-1, 0, 0xffffff)
  canvas.set(4, 2, 0xffffff)
  canvas.set(1.6, 2.2, 0xabcdef)
  assert.equal(canvas.pixels.filter((pixel) => pixel !== 0).length, 1)
  assert.equal(canvas.get(1, 2), 0xabcdef)
})

test("night grading darkens and cools a pixel", () => {
  const canvas = createCanvas(1, 1)
  canvas.fill(0xc0c0c0)
  grade(canvas, { daylight: 0, rain: 0, warmth: 0 })
  const [red, , blue] = channels(canvas.get(0, 0))
  assert.ok(red < 0x80)
  assert.ok(blue > red)
})

test("lit pixels keep their colour through grading", () => {
  const canvas = createCanvas(2, 1)
  canvas.fill(0xc0c0c0)
  canvas.light(1, 0, 0xfff3a0)
  grade(canvas, { daylight: 0, rain: 0, warmth: 0 })
  assert.equal(canvas.get(1, 0), 0xfff3a0)
})

test("daylight with no rain leaves pixels as drawn", () => {
  const canvas = createCanvas(1, 1)
  canvas.fill(0x336699)
  grade(canvas, { daylight: 1, rain: 0, warmth: 0 })
  assert.equal(canvas.get(0, 0), 0x336699)
})

test("snow falls only when the mood brings weather", async () => {
  const { snow } = await import("../../src/wallpaper/canvas.ts")
  const canvas = createCanvas(40, 20)
  canvas.fill(0x203040)
  snow(canvas, 3, { daylight: 1, rain: 0, warmth: 0 })
  assert.equal(canvas.pixels.filter((pixel) => pixel !== 0x203040).length, 0)
  snow(canvas, 3, { daylight: 1, rain: 1, warmth: 0 })
  const flakes = canvas.pixels.filter((pixel) => pixel !== 0x203040)
  assert.ok(flakes.length > 5)
  assert.ok(flakes.every((pixel) => channels(pixel)[2] > 0x40), "flakes are pale")
})

test("rain rings land only on water", async () => {
  const { rain } = await import("../../src/wallpaper/canvas.ts")
  const paint = (wet: ((x: number, y: number) => boolean) | null) => {
    const canvas = createCanvas(80, 40)
    canvas.fill(0x203040)
    rain(canvas, 2.5, { daylight: 1, rain: 1, warmth: 0 }, wet)
    return Array.from(canvas.pixels)
  }
  assert.deepEqual(paint(() => false), paint(null), "no rings on dry land")
  assert.notDeepEqual(paint(() => true), paint(null), "rings on water")
})
