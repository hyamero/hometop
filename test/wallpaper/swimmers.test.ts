import assert from "node:assert/strict"
import { test } from "node:test"
import { createCanvas } from "../../src/wallpaper/canvas.ts"
import { fishKinds } from "../../src/wallpaper/fish.ts"
import { species } from "../../src/wallpaper/species/index.ts"
import { roamer } from "../../src/wallpaper/swimmers.ts"

const box = { x: 10, y: 4, width: 100, height: 30 }

test("a roamer stays in its box for hours, in still water and in a current", () => {
  for (const flow of [0, 4]) {
    for (let index = 0; index < 6; index++) {
      const path = roamer(index, box, flow, 1.6)
      for (let phase = 0; phase < 5000; phase += 0.7) {
        const [x, y] = path.at(phase)
        const shown = x + path.shift(phase)
        assert.ok(shown >= box.x && shown <= box.x + box.width, `flow ${flow} fish ${index} x ${shown.toFixed(1)} at ${phase}`)
        assert.ok(y >= box.y && y <= box.y + box.height, `flow ${flow} fish ${index} y ${y.toFixed(1)} at ${phase}`)
      }
    }
  }
})

const still = { offset: () => [2, 3] as const, paint: (_x: number, _y: number, color: number) => color ^ 0x101010 }
const clear = () => [0, 0] as const
const everywhere = () => true

function snapshot(kind: (typeof fishKinds)[number], phase: number) {
  const canvas = createCanvas(120, 40)
  canvas.fill(0x204050)
  const swimmers = species[kind].create(box, { big: true, flow: 0, seed: 0 })
  swimmers.update(phase, phase, 0.1)
  swimmers.shadows(canvas, still)
  swimmers.draw(canvas, phase, clear, "under", everywhere)
  swimmers.draw(canvas, phase, clear, "surface", everywhere)
  return Array.from(canvas.pixels)
}

test("every kind of fish shows up and moves", () => {
  for (const kind of fishKinds) {
    const first = snapshot(kind, 3)
    assert.ok(first.filter((pixel) => pixel !== 0x204050).length > 20, `${kind} paints itself`)
    assert.notDeepEqual(snapshot(kind, 9), first, `${kind} moves`)
  }
})

test("fish fit a pond too small to swim in", () => {
  for (const kind of fishKinds) {
    const canvas = createCanvas(1, 1)
    const swimmers = species[kind].create({ x: 0, y: 0, width: 1, height: 1 }, { big: false, flow: 0, seed: 0 })
    for (const seconds of [0, 1, 60]) {
      swimmers.update(seconds, seconds, 0.1)
      swimmers.shadows(canvas, still)
      swimmers.draw(canvas, seconds, clear, "under", everywhere)
      swimmers.draw(canvas, seconds, clear, "surface", everywhere)
    }
  }
})
