import { mix } from "../../core/color.ts"
import type { Canvas } from "../canvas.ts"
import { blob, hash, line, pick, smoothstep } from "../paint.ts"
import { type Darter, facing, type Point, type Pose, pose, posed, roamer, type Species, shoal, type Tone, together } from "../swimmers.ts"

type Look = { base: number; light: number; dark: number; stripe: number; spot: number; leg: number; web: number; eye: number }

const looks: [Look, ...Look[]] = [
  { base: 0x4a8a36, light: 0x6aa848, dark: 0x2c5a22, stripe: 0x9ad06a, spot: 0x2a4a1c, leg: 0x3e7a2e, web: 0x5a9a42, eye: 0xe0b83a },
  { base: 0x7a6a3a, light: 0x9a8a4a, dark: 0x4a3e22, stripe: 0xb8a860, spot: 0x3a3018, leg: 0x6a5a30, web: 0x8a7a44, eye: 0xe0b83a },
]

type Frog = { index: number; look: Look; deep: number; travel: number; path: ReturnType<typeof roamer> }
type Kick = Pose & { extend: number }

const kickSeconds = 1.7
const thrust = 0.22
const restShare = 0.35

const lerp = (from: Point, to: Point, share: number): Point => [from[0] + (to[0] - from[0]) * share, from[1] + (to[1] - from[1]) * share]

function kick(frog: Frog, seconds: number, step: number): Kick {
  const clock = seconds / kickSeconds + hash(frog.index)
  const beat = clock % 1
  const resting = hash(Math.floor(clock) * 3.7 + frog.index) < restShare
  const push = resting || beat >= thrust ? 0 : Math.sin((beat / thrust) * Math.PI)
  frog.travel += step * (0.12 + push * 2.4)
  const extend = resting ? 0.15 : beat < thrust ? smoothstep(beat / thrust) : 1 - smoothstep((beat - thrust) / 0.45)
  return { ...pose(frog.path, frog.travel), extend }
}

function drawFrog(canvas: Canvas, frog: Frog, where: Kick, _seconds: number, tone: Tone): void {
  const { x, y, ax, ay, extend } = where
  const { look } = frog
  const at = facing(where)
  for (const side of [-1, 1]) {
    const knee = lerp(at(0.3, side * 3.2), at(-4.2, side * 2), extend)
    const foot = lerp(at(-2.4, side * 3.6), at(-7.4, side * 1.6), extend)
    line(canvas, ...at(-1.9, side * 1.1), ...knee, tone(look.leg))
    line(canvas, ...knee, ...foot, tone(look.leg))
    canvas.set(foot[0] - ax * 0.7 - ay * side * 0.7, foot[1] - ay * 0.7 + ax * side * 0.7, tone(look.web))
    canvas.set(foot[0] - ax * 0.9, foot[1] - ay * 0.9, tone(look.web))
    line(canvas, ...at(1.1, side * 1.4), ...at(2.5 - extend * 0.9, side * 2.7), tone(look.leg))
  }
  blob(canvas, x, y, 2.9, 2.2, Math.atan2(ay, ax), (px, py, _below, along, across) => {
    const lit = -(px + 0.5 - x + (py + 0.5 - y)) / 3
    if (Math.abs(across) < 0.25 && along < 0.7) return tone(look.stripe)
    if (along * along + across * across > 0.72) return tone(lit > 0 ? look.base : look.dark)
    if (hash(Math.round(along * 3) * 7.1 + Math.round(across * 2) * 3.3 + frog.index) > 0.7) return tone(look.spot)
    return tone(lit > 0.35 ? look.light : look.base)
  })
  for (const side of [-1, 1]) canvas.set(...at(2, side * 1.4), tone(look.eye))
}

function drawTadpole(canvas: Canvas, { x, y, ax, ay, one }: Darter, seconds: number, tone: Tone): void {
  const body = 0x4a4430
  canvas.set(x, y, tone(0x8a7e56))
  canvas.set(x - ax * 0.9, y - ay * 0.9, tone(body))
  canvas.set(x - ay * 0.8, y + ax * 0.8, tone(body))
  for (let reach = 1; reach <= 3; reach++) {
    const wag = Math.sin(seconds * 14 + one.index * 2 + reach * 1.2) * 0.35 * reach
    const px = x - ax * (1 + reach) - ay * wag
    const py = y - ay * (1 + reach) + ax * wag
    canvas.set(px, py, mix(canvas.get(px, py), tone(0x6a6044), 0.8 - reach * 0.17))
  }
}

export const frogs: Species = {
  create: (box, stocking) => {
    const { big, flow, seed } = stocking
    const tadpoles = shoal(box, { ...stocking, seed: seed + 50 }, { shoals: big ? 2 : 1, size: big ? 10 : 8, pace: 1.2, spread: 10, lagSpan: 2.6, jitter: 3.2, deep: 0.15, trail: 2, paint: drawTadpole })
    const members = Array.from({ length: big ? 2 : 1 }, (_, at): Frog => {
      const index = seed + 40 + at * 9
      return { index, look: pick(looks, at), deep: 0.05, travel: hash(index) * 40, path: roamer(index, box, flow, 1.4) }
    })
    const swimmers = posed(members, (frog, _phase, seconds, step) => kick(frog, seconds, step), (_at, { x, y }) => [{ x, y, radius: 2.6 }], drawFrog)
    return together([tadpoles, swimmers])
  },
}
