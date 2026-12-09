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
