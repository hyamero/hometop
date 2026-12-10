import assert from "node:assert/strict"
import { test } from "node:test"
import { createSteady } from "../../src/wallpaper/steady.ts"

test("a colour that moves by a few steps keeps showing the old one", () => {
  const steady = createSteady()
  steady.settle(Uint32Array.of(0x405060))
  assert.equal(steady.settle(Uint32Array.of(0x445262))[0], 0x405060)
})

test("a colour that moves visibly shows at once", () => {
  const steady = createSteady()
  steady.settle(Uint32Array.of(0x405060))
  assert.equal(steady.settle(Uint32Array.of(0x405068))[0], 0x405068)
})

test("a slow drift shows once it has added up", () => {
  const steady = createSteady()
  steady.settle(Uint32Array.of(0x000000))
  const shown = [1, 2, 3, 4, 5, 6].map((step) => steady.settle(Uint32Array.of(step))[0])
  assert.deepEqual(shown, [0, 0, 0, 0, 5, 5])
})

test("a canvas of a new size starts fresh", () => {
  const steady = createSteady()
  steady.settle(Uint32Array.of(0x405060))
  assert.deepEqual([...steady.settle(Uint32Array.of(0x415060, 0x101010))], [0x415060, 0x101010])
})
