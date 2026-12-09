import assert from "node:assert/strict"
import { test } from "node:test"
import { createCanvas, grade } from "../../src/wallpaper/canvas.ts"
import { fishKinds } from "../../src/wallpaper/fish.ts"
import { createPonds } from "../../src/wallpaper/places/index.ts"

const day = { daylight: 1, rain: 0, warmth: 0 }
const night = { daylight: 0, rain: 0, warmth: 0 }

test("the places, in the order c steps through them", () => {
  assert.deepEqual(createPonds().map((pond) => pond.id), ["lily", "garden", "shallows", "maple", "lanterns", "frozen", "stream", "zen"])
})

test("every place paints its whole canvas with every fish, at any size and hour", () => {
  for (const pond of createPonds()) {
    for (const kind of fishKinds) {
      pond.stock(kind)
      for (const [width, height] of [[1, 1], [7, 3], [92, 34], [196, 60]] as const) {
        const canvas = createCanvas(width, height)
        for (const seconds of [0, 1.5, 3600]) {
          const mood = seconds > 100 ? night : day
          pond.draw(canvas, seconds, mood)
          assert.equal(canvas.pixels.filter((pixel) => pixel === 0).length, 0, `${pond.id} with ${kind} at ${width}×${height}, ${seconds}s`)
          grade(canvas, mood)
          pond.lights?.(canvas, seconds, mood)
        }
      }
    }
  }
})

test("each place has its own fish until it is stocked with another", () => {
  const own = Object.fromEntries(createPonds().map((pond) => [pond.id, pond.fish]))
  assert.deepEqual(own, { lily: "koi", garden: "koi", shallows: "mixed", maple: "ducks", lanterns: "goldfish", frozen: "koi", stream: "koi", zen: "axolotls" })
})

test("restocking a pond changes what swims in it", () => {
  const [pond] = createPonds()
  assert.ok(pond)
  const paint = () => {
    const canvas = createCanvas(120, 40)
    pond.draw(canvas, 4, day)
    return Array.from(canvas.pixels)
  }
  const koi = paint()
  pond.stock("turtles")
  assert.notDeepEqual(paint(), koi)
})

test("the frozen pond snows instead of raining", () => {
  const weather = Object.fromEntries(createPonds().map((pond) => [pond.id, pond.weather ?? "rain"]))
  assert.equal(weather.frozen, "snow")
  assert.equal(weather.lily, "rain")
})

test("the lanterns light up the night and not the day", () => {
  const lanterns = createPonds().find((pond) => pond.id === "lanterns")
  assert.ok(lanterns?.lights)
  for (const [mood, lit] of [[day, false], [night, true]] as const) {
    const canvas = createCanvas(160, 50)
    lanterns.draw(canvas, 5, mood)
    grade(canvas, mood)
    const before = Array.from(canvas.pixels)
    lanterns.lights(canvas, 5, mood)
    assert.equal(Array.from(canvas.pixels).some((pixel, at) => pixel !== before[at]), lit)
  }
})

test("the mountain stream keeps its banks in the smallest pond", async () => {
  const { stream } = await import("../../src/wallpaper/places/stream.ts")
  for (const height of [6, 8, 12, 46]) {
    const layout = stream.plan(196, height)
    for (let x = 0; x < 196; x++) {
      for (let y = 0; y < height; y++) {
        const depth = layout.depthAt(x, y)
        assert.ok(Number.isFinite(depth) && depth <= 1, `${height} px tall: depth ${depth} at ${x},${y}`)
      }
    }
  }
})
