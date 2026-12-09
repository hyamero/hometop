import assert from "node:assert/strict"
import { test } from "node:test"
import { createCanvas } from "../../src/wallpaper/canvas.ts"
import { createRipples } from "../../src/wallpaper/ripples.ts"

const stepMs = 1000 / 30

function frames(ripples: { advance(ms: number): void }, count: number) {
  for (let index = 0; index < count; index++) ripples.advance(stepMs)
}

function striped(width: number, height: number) {
  const canvas = createCanvas(width, height)
  for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) canvas.set(x, y, (x + y) % 4 < 2 ? 0x204060 : 0x406080)
  return canvas
}

function changed(width: number, height: number, refract: (canvas: ReturnType<typeof createCanvas>) => void) {
  const before = striped(width, height)
  const after = striped(width, height)
  refract(after)
  const spots: { x: number; y: number }[] = []
  for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) if (before.get(x, y) !== after.get(x, y)) spots.push({ x, y })
  return spots
}

test("still water bends nothing and asks for no frames", () => {
  const ripples = createRipples(40, 30)
  assert.equal(ripples.moving, false)
  assert.deepEqual(changed(40, 30, ripples.refract), [])
})

test("a drop spreads out in a ring and bends the pond under it", () => {
  const ripples = createRipples(60, 40)
  ripples.drop(30, 20, 3)
  assert.equal(ripples.moving, true)
  frames(ripples, 4)
  const early = changed(60, 40, ripples.refract)
  frames(ripples, 8)
  const later = changed(60, 40, ripples.refract)
  const reach = (spots: { x: number; y: number }[]) => Math.max(...spots.map(({ x, y }) => Math.hypot(x - 30, y - 20)))
  assert.ok(early.length > 0, "the pond bends near the drop")
  assert.ok(reach(later) > reach(early) + 3, `the ring grows: ${reach(early)} → ${reach(later)}`)
})

test("ripples settle back to still water", () => {
  const ripples = createRipples(60, 40)
  ripples.drop(30, 20, 3)
  frames(ripples, 30 * 15)
  assert.equal(ripples.moving, false)
  assert.deepEqual(changed(60, 40, ripples.refract), [])
})

test("a long pause does not run the water ahead in one burst", () => {
  const ripples = createRipples(60, 40)
  ripples.drop(30, 20, 3)
  ripples.advance(60_000)
  assert.equal(ripples.moving, true, "a stall of a minute still shows the ripple")
})

const leftHalfWet = (x: number) => x < 30

test("a drop on the bank makes no ripple", () => {
  const ripples = createRipples(60, 40)
  ripples.shore(leftHalfWet)
  ripples.drop(45, 20, 3)
  assert.equal(ripples.moving, false)
})

test("ripples stop at the shore and leave the bank still", () => {
  const ripples = createRipples(60, 40)
  ripples.shore(leftHalfWet)
  ripples.drop(25, 20, 3)
  frames(ripples, 12)
  const spots = changed(60, 40, ripples.refract)
  assert.ok(spots.length > 0, "the water bends")
  assert.deepEqual(spots.filter(({ x }) => x >= 30), [], "the bank does not")
})

test("a pond whose shore changes takes the new shore", () => {
  const ripples = createRipples(60, 40)
  ripples.shore(leftHalfWet)
  ripples.shore(null)
  ripples.drop(45, 20, 3)
  assert.equal(ripples.moving, true)
})

test("a click lands on the pixel under it, right up against the shore", () => {
  const bankOnTheLeft = createRipples(60, 40)
  bankOnTheLeft.shore((x) => x >= 30)
  bankOnTheLeft.drop(29.5, 21, 4)
  assert.equal(bankOnTheLeft.moving, false, "the last bank pixel")
  const bankOnTheRight = createRipples(60, 40)
  bankOnTheRight.shore(leftHalfWet)
  bankOnTheRight.drop(29.5, 21, 4)
  assert.equal(bankOnTheRight.moving, true, "the last water pixel")
})

function channelChange(a: number, b: number): number {
  return Math.max(...[16, 8, 0].map((shift) => Math.abs(((a >> shift) & 255) - ((b >> shift) & 255))))
}

test("a drop dies away within three seconds", () => {
  const ripples = createRipples(60, 40)
  ripples.drop(30, 20, 3)
  frames(ripples, 30 * 3)
  assert.equal(ripples.moving, false)
})

test("the waves catch the light softly and stay near the drop", () => {
  const ripples = createRipples(60, 40)
  ripples.drop(30, 20, 3)
  let brightest = 0
  let widest = 0
  for (let frame = 0; frame < 30 * 3; frame++) {
    ripples.advance(stepMs)
    const before = striped(60, 40)
    const after = striped(60, 40)
    ripples.refract(after)
    let bent = 0
    for (let at = 0; at < before.pixels.length; at++) {
      const change = channelChange(before.pixels[at] ?? 0, after.pixels[at] ?? 0)
      if (change > 0) bent++
      brightest = Math.max(brightest, change)
    }
    widest = Math.max(widest, bent)
  }
  assert.ok(brightest <= 70, `the brightest glint changes a channel by ${brightest}`)
  assert.ok(widest <= 60 * 40 * 0.4, `at most ${widest} of ${60 * 40} pixels bend at once`)
})
