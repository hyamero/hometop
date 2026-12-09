import { mix } from "../../core/color.ts"
import type { Canvas } from "../canvas.ts"
import { blob, disc, hash, type Joint, shadowOf } from "../paint.ts"
import { facing, type Point, roamer, type Species, track, veil, type Wet } from "../swimmers.ts"

type Look = { body: number; fleck: number; wing: number; speculum: number; tail: number; head: number; headLit: number; bill: number; eye: number; breast?: number; ring?: number }

const hen: Look = { body: 0x8a6a46, fleck: 0x6a4e32, wing: 0x5e4430, speculum: 0x3a5cc8, tail: 0x4a3422, head: 0x7a5c3c, headLit: 0x947250, bill: 0xd88a30, eye: 0x1e140c }
const drake: Look = { body: 0xb4b0a4, fleck: 0xa09c90, wing: 0x8a7c6a, speculum: 0x3a5cc8, tail: 0x1e1e24, head: 0x1a5e34, headLit: 0x2e8a4c, bill: 0xe6c440, eye: 0x0c0c0c, breast: 0x6a3220, ring: 0xf0f0e6 }

const still: Joint = { x: 0, y: 0, normalX: 0, normalY: 1 }
const point = (trail: readonly Joint[], index: number) => trail[index] ?? trail.at(-1) ?? still

function heading(trail: readonly Joint[], index: number): Point {
  const a = point(trail, index)
  const b = trail[index + 1] ?? a
  const length = Math.hypot(a.x - b.x, a.y - b.y) || 1
  return [(a.x - b.x) / length, (a.y - b.y) / length]
}

function drawDuck(canvas: Canvas, x: number, y: number, [ax, ay]: Point, look: Look): void {
  const at = facing({ x, y, ax, ay })
  blob(canvas, x, y, 3.6, 2.5, Math.atan2(ay, ax), (px, py, _below, along, across) => {
    const lit = -(px + 0.5 - x + (py + 0.5 - y)) / 3.6
    if (along < -0.72) return look.tail
    if (Math.abs(across) > 0.6 && along > -0.55 && along < -0.05) return look.speculum
    if (Math.abs(across) > 0.5 && along < 0.35) return look.wing
    if (look.breast !== undefined && along > 0.5) return look.breast
    const base = hash(Math.round(along * 3) * 7 + Math.round(across * 2) * 3) > 0.6 ? look.fleck : look.body
    return lit > 0.35 ? mix(base, 0xffffff, 0.15) : base
  })
  if (look.ring !== undefined) for (const side of [-1, 0, 1]) canvas.set(...at(2.6, side), look.ring)
  const [hx, hy] = at(3.6, 0)
  disc(canvas, hx, hy, 1.5, (_px, _py, _below, dx, dy) => (-(dx + dy) > 0.4 ? look.headLit : look.head))
  for (const side of [-0.5, 0.5]) {
    canvas.set(...at(5.1, side), look.bill)
    canvas.set(...at(5.7, side), look.bill)
  }
  for (const side of [-1, 1]) canvas.set(...at(3.9, side * 1.1), look.eye)
}

function drawDuckling(canvas: Canvas, x: number, y: number, [ax, ay]: Point): void {
  const at = facing({ x, y, ax, ay })
  disc(canvas, x, y, 1.6, (_px, _py, _below, dx, dy) => (Math.hypot(dx, dy) < 0.9 ? 0x6a5030 : 0xe8c850))
  disc(canvas, ...at(1.9, 0), 0.9, () => 0xf2d462)
  canvas.set(...at(2.9, 0), 0x4a3a28)
}

const wakeTint = 0xcfe6ea

function wake(ripple: (x: number, y: number, color: number, alpha: number) => void, wet: Wet, trail: readonly Joint[], start: number, length: number, spread: number): void {
  for (let behind = 2; behind < length; behind++) {
    const joint = trail[start + behind]
    if (!joint) break
    const arm = 0.8 + (behind - 1) * 0.45 * spread
    for (const side of [-1, 1]) {
      const x = joint.x + joint.normalX * arm * side
      const y = joint.y + joint.normalY * arm * side
      if (wet(x, y)) ripple(x, y, wakeTint, 0.32 * (1 - behind / length))
    }
  }
}

export const ducks: Species = {
  create: (box, { big, flow, seed }) => {
    const henPath = roamer(seed + 5, box, flow, 0.55)
    const drakePath = big ? roamer(seed + 8, box, flow, 0.5) : null
    const brood = big ? 4 : 3
    const spot = (duckling: number) => 9 + duckling * 6
    let henTrail: Joint[] = []
    let drakeTrail: Joint[] = []
    return {
      update: (phase, seconds) => {
        henTrail = track(henPath, phase, spot(brood) + 2).map((joint, index) => {
          const bob = index > 4 ? Math.sin(seconds * 3 + index) * 0.35 : 0
          return { ...joint, x: joint.x + joint.normalX * bob, y: joint.y + joint.normalY * bob }
        })
        if (drakePath) drakeTrail = track(drakePath, phase, 20)
      },
      shadows: (canvas, shade) => {
        const mother = point(henTrail, 0)
        const rounds = [{ x: mother.x, y: mother.y, radius: 3 }]
        for (let duckling = 0; duckling < brood; duckling++) {
          const { x, y } = point(henTrail, spot(duckling))
          rounds.push({ x, y, radius: 1.6 })
        }
        if (drakePath) rounds.push({ x: point(drakeTrail, 0).x, y: point(drakeTrail, 0).y, radius: 3 })
        const [dx, dy] = shade.offset(mother.x, mother.y, 0)
        shadowOf(canvas, rounds, dx, dy, shade.paint)
      },
      draw: (canvas, _seconds, _sink, layer, wet) => {
        if (layer !== "surface") return
        const ripple = veil(canvas)
        wake(ripple, wet, henTrail, 2, 16, 1)
        for (let duckling = 0; duckling < brood; duckling++) wake(ripple, wet, henTrail, spot(duckling), 6, 0.6)
        if (drakePath) wake(ripple, wet, drakeTrail, 2, 16, 1)
        for (let duckling = brood - 1; duckling >= 0; duckling--) {
          const { x, y } = point(henTrail, spot(duckling))
          drawDuckling(canvas, x, y, heading(henTrail, spot(duckling)))
        }
        const mother = point(henTrail, 0)
        drawDuck(canvas, mother.x, mother.y, heading(henTrail, 0), hen)
        if (drakePath) drawDuck(canvas, point(drakeTrail, 0).x, point(drakeTrail, 0).y, heading(drakeTrail, 0), drake)
      },
    }
  },
}
