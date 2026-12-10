import assert from "node:assert/strict"
import { test } from "node:test"
import { createCanvas, grade } from "../../src/wallpaper/canvas.ts"
import { fishKinds } from "../../src/wallpaper/fish.ts"
import { createScenes } from "../../src/wallpaper/places/index.ts"

const createPonds = () => createScenes().ponds

const day = { daylight: 1, rain: 0, warmth: 0 }
const night = { daylight: 0, rain: 0, warmth: 0 }

test("the scenes, in the order c steps through them, the nebula first", () => {
  assert.deepEqual(createScenes().scenes.map((scene) => scene.id), ["nebula", "ridgeline", "meadow", "marble", "lily", "shallows", "maple"])
  assert.deepEqual(createPonds().map((pond) => pond.id), ["lily", "shallows", "maple"])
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
  assert.deepEqual(own, { lily: "koi", shallows: "mixed", maple: "ducks" })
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

test("the ridgeline snows instead of raining", () => {
  const weather = Object.fromEntries(createScenes().scenes.map((scene) => [scene.id, scene.weather ?? "rain"]))
  assert.equal(weather.ridgeline, "snow")
  assert.equal(weather.lily, "rain")
})

test("every scene not on water answers a click and plays it out", () => {
  for (const scene of createScenes().scenes.filter((one) => one.surface !== "water")) {
    assert.ok(scene.touch && scene.busy, scene.id)
    const canvas = createCanvas(120, 40)
    scene.draw(canvas, 10, day)
    const calm = Array.from(canvas.pixels)
    assert.equal(scene.busy(), false, `${scene.id} starts calm`)
    scene.touch(60, 20)
    assert.equal(scene.busy(), true, `${scene.id} is busy once clicked`)
    scene.draw(canvas, 10.5, day)
    const touched = Array.from(canvas.pixels)
    scene.draw(canvas, 10.5, day)
    assert.deepEqual(Array.from(canvas.pixels), touched, `${scene.id} draws the same picture twice at one time`)
    assert.notDeepEqual(touched, calm, `${scene.id} shows the click`)
    scene.draw(canvas, 30, day)
    assert.equal(scene.busy(), false, `${scene.id} settles again`)
  }
})

test("the marble draws at 3 frames a second, the other scenes at the usual pace", () => {
  const paces = Object.fromEntries(createScenes().scenes.map((scene) => [scene.id, scene.fps ?? 8]))
  assert.deepEqual(paces, { nebula: 8, ridgeline: 8, meadow: 8, marble: 3, lily: 8, shallows: 8, maple: 8 })
})

test("the nebula shines the same by day and by night, and the meadow's fireflies come out only at night", () => {
  const scenes = createScenes().scenes
  const nebula = scenes.find((scene) => scene.id === "nebula")
  assert.ok(nebula)
  const shot = (mood: typeof day) => {
    const canvas = createCanvas(120, 40)
    nebula.draw(canvas, 5, mood)
    grade(canvas, mood)
    return Array.from(canvas.pixels)
  }
  assert.deepEqual(shot(night), shot(day))
  const meadow = scenes.find((scene) => scene.id === "meadow")
  assert.ok(meadow?.lights)
  for (const [mood, lit] of [[day, false], [night, true]] as const) {
    const canvas = createCanvas(160, 50)
    let changed = false
    for (const seconds of [1, 2, 3, 4, 5]) {
      meadow.draw(canvas, seconds, mood)
      grade(canvas, mood)
      const before = Array.from(canvas.pixels)
      meadow.lights(canvas, seconds, mood)
      changed ||= Array.from(canvas.pixels).some((pixel, at) => pixel !== before[at])
    }
    assert.equal(changed, lit)
  }
})
