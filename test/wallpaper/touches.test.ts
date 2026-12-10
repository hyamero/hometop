import assert from "node:assert/strict"
import { test } from "node:test"
import { createTouches } from "../../src/wallpaper/touches.ts"

test("a touch starts at the next frame and plays out for its lifetime", () => {
  const touches = createTouches(2)
  assert.equal(touches.busy, false)
  touches.add(4, 5)
  assert.equal(touches.busy, true)
  assert.deepEqual(touches.at(10), [{ x: 4, y: 5, age: 0 }])
  assert.deepEqual(touches.at(11.5), [{ x: 4, y: 5, age: 1.5 }])
  assert.equal(touches.busy, true)
  assert.deepEqual(touches.at(12), [])
  assert.equal(touches.busy, false)
})

test("a burst of clicks keeps only the latest few", () => {
  const touches = createTouches(2, 3)
  for (let x = 0; x < 10; x++) touches.add(x, 0)
  assert.deepEqual(touches.at(0).map((touch) => touch.x), [7, 8, 9])
})

test("a clock that jumps back, as on a new canvas, drops the old touches", () => {
  const touches = createTouches(2)
  touches.add(1, 1)
  touches.at(50)
  assert.deepEqual(touches.at(3), [])
})
