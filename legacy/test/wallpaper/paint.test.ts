import assert from "node:assert/strict"
import { test } from "node:test"
import { spine } from "../../src/wallpaper/paint.ts"

test("a swimmer's joints stay a pixel apart even where its path slows to turn", () => {
  const fullScreenKoi = (phase: number) => [200 + 180 * Math.sin(phase * 0.21 + 1.7), 40 + 30 * Math.sin(phase * 0.27 + 2.9)] as const
  for (let phase = 0; phase < 200; phase += 0.37) {
    const joints = spine(fullScreenKoi, phase, 10)
    for (let index = 1; index < joints.length; index++) {
      const a = joints[index - 1]
      const b = joints[index]
      const gap = a && b ? Math.hypot(a.x - b.x, a.y - b.y) : 0
      assert.ok(gap > 0.5 && gap < 1.5, `phase ${phase}: joints ${index - 1}→${index} are ${gap.toFixed(2)} px apart`)
    }
  }
})

test("a swimmer that has stopped still keeps its body in one piece", () => {
  const parked = () => [10, 10] as const
  const joints = spine(parked, 5, 6)
  assert.equal(joints.length, 6)
  for (const joint of joints) assert.ok(Number.isFinite(joint.x) && Number.isFinite(joint.normalX))
})

test("fbm noise stays between 0 and 1 and drifts smoothly", async () => {
  const { fbm } = await import("../../src/wallpaper/paint.ts")
  for (let x = 0; x < 40; x += 0.37) {
    const value = fbm(x, x * 0.5, 3)
    assert.ok(value >= 0 && value <= 1, `fbm(${x}) = ${value}`)
    assert.ok(Math.abs(fbm(x + 0.01, x * 0.5, 3) - value) < 0.05)
  }
})

test("band dithers between neighbouring tones and never leaves the list", async () => {
  const { band } = await import("../../src/wallpaper/paint.ts")
  const tones = [1, 2, 3, 4] as const
  assert.equal(band(tones, 0, 0, 0, 0), 1)
  assert.equal(band(tones, 1, 0, 0, 0), 4)
  const halfway = new Set(Array.from({ length: 16 }, (_, at) => band(tones, 0.5, at % 4, Math.floor(at / 4), 1)))
  assert.deepEqual([...halfway].sort(), [2, 3])
  assert.equal(band(tones, 9, 3, 3, 1), 4)
})

test("pick wraps any index into the list", async () => {
  const { pick } = await import("../../src/wallpaper/paint.ts")
  assert.equal(pick(["a", "b", "c"], 4), "b")
  assert.equal(pick(["a", "b", "c"], -1), "c")
})
