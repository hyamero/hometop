import { mix } from "../../core/color.ts"
import type { Canvas } from "../canvas.ts"
import { darkness, type Mood } from "../mood.ts"
import { band, hash } from "../paint.ts"

type Gradient = readonly [top: number, middle: number, horizon: number]

const day: Gradient = [0x3f7fc6, 0x7fb3e0, 0xcfe6f2]
const dusk: Gradient = [0x2b3a7a, 0xb46a8a, 0xf2a35e]
const night: Gradient = [0x050a1c, 0x0b1430, 0x1c2850]
const overcast: Gradient = [0x6c7a88, 0x8a96a2, 0xa9b2ba]
const tones = 7

/** The sky's colours from the top down for a mood. Night and rain are painted here, not graded, so the sky can glow at dusk. */
export function skyTones(mood: Mood): [number, ...number[]] {
  const at = (gradient: Gradient, share: number) => (share < 0.5 ? mix(gradient[0], gradient[1], share * 2) : mix(gradient[1], gradient[2], share * 2 - 1))
  const list = Array.from({ length: tones }, (_, index) => {
    const share = index / (tones - 1)
    const lit = mix(at(night, share), at(day, share), mood.daylight)
    const warmed = mix(lit, at(dusk, share), mood.warmth * 0.85)
    return mix(warmed, mix(at(overcast, share), at(night, share), 1 - mood.daylight), mood.rain * 0.7)
  })
  return [list[0] ?? day[0], ...list.slice(1)]
}

export type Sky = { top: number; horizon: number }

/** Paints the sky down to `horizon` as lit pixels, so grading leaves it alone. */
export function drawSky(canvas: Canvas, sky: Sky, mood: Mood): void {
  const list = skyTones(mood)
  const span = Math.max(1, sky.horizon - sky.top)
  for (let y = sky.top; y < sky.horizon; y++) {
    for (let x = 0; x < canvas.width; x++) canvas.light(x, y, band(list, (y - sky.top) / span, x, y, 1.4))
  }
}

/** Stars come out after dusk and twinkle in steps, so few change from one frame to the next. */
export function drawStars(canvas: Canvas, horizon: number, seconds: number, mood: Mood): void {
  const dark = darkness(mood, 0.45) * (1 - mood.rain)
  if (dark <= 0) return
  const count = Math.round((canvas.width * horizon) / 90)
  for (let index = 0; index < count; index++) {
    const x = Math.floor(hash(index + 0.21) * canvas.width)
    const y = Math.floor(hash(index + 0.43) * horizon * 0.85)
    const glow = Math.round((0.6 + 0.4 * Math.sin(seconds * (0.5 + hash(index + 0.6)) + index)) * 3) / 3
    canvas.light(x, y, mix(canvas.get(x, y), 0xf4f6ff, dark * glow * (0.4 + hash(index + 0.8) * 0.6)))
  }
}

/** The sun sinks toward the horizon on the right as the light fades; the moon shows on the left in the dark. */
export function drawSunAndMoon(canvas: Canvas, horizon: number, mood: Mood): void {
  const { width } = canvas
  const radius = Math.max(1.5, Math.min(4, horizon / 6))
  const clear = 1 - mood.rain * 0.8
  if (mood.daylight > 0.05) {
    const y = horizon - 1 - (horizon * 0.75 - radius) * Math.max(0, mood.daylight - mood.warmth * 0.35)
    const sun = mix(0xfff3c4, 0xffb060, mood.warmth)
    lightDisc(canvas, width * 0.78, y, radius, (under) => mix(under, sun, clear * Math.min(1, mood.daylight * 3)))
  }
  const dark = darkness(mood, 0.35)
  if (dark > 0) {
    lightDisc(canvas, width * 0.2, horizon * 0.28, radius * 0.8, (under, dx, dy) => {
      const shade = Math.hypot(dx + radius * 0.45, dy - radius * 0.2) < radius * 0.7 ? 0.35 : 1
      return mix(under, 0xe8ecf6, dark * clear * shade)
    })
  }
}

function lightDisc(canvas: Canvas, cx: number, cy: number, radius: number, paint: (under: number, dx: number, dy: number) => number): void {
  lightEllipse(canvas, cx, cy, radius, radius, (_x, _y, under, down, across) => paint(under, across * radius, down * radius))
}

/** An ellipse of lit pixels; `down` and `across` run from -1 to 1 over it. */
export function lightEllipse(canvas: Canvas, cx: number, cy: number, rx: number, ry: number, paint: (x: number, y: number, under: number, down: number, across: number) => number): void {
  for (let y = Math.floor(cy - ry); y <= Math.ceil(cy + ry); y++) {
    for (let x = Math.floor(cx - rx); x <= Math.ceil(cx + rx); x++) {
      const across = (x + 0.5 - cx) / rx
      const down = (y + 0.5 - cy) / ry
      if (across * across + down * down <= 1) canvas.light(x, y, paint(x, y, canvas.get(x, y), down, across))
    }
  }
}

export type Cloud = { x: number; y: number; speed: number; puffs: { dx: number; dy: number; rx: number; ry: number }[] }

/** Clouds whose middles sit between `from` and `to` of the height, as shares from the top. */
export function planClouds(width: number, height: number, from: number, to: number): Cloud[] {
  return Array.from({ length: Math.max(2, Math.round(width / 38)) }, (_, index): Cloud => {
    const size = 2 + hash(index + 0.4) * 3
    return {
      x: hash(index + 0.1) * (width + 60),
      y: (from + hash(index + 0.2) * (to - from)) * height,
      speed: 0.25 + hash(index + 0.3) * 0.5,
      puffs: Array.from({ length: 3 + Math.floor(hash(index + 0.5) * 4) }, (_, puff) => ({
        dx: (hash(index * 9 + puff + 0.6) - 0.5) * size * 5,
        dy: (hash(index * 9 + puff + 0.7) - 0.5) * size * 0.8,
        rx: size * (1 + hash(index * 9 + puff + 0.8)),
        ry: size * (0.5 + hash(index * 9 + puff + 0.9) * 0.4),
      })),
    }
  })
}

function cloudColor(mood: Mood): readonly [light: number, shade: number] {
  const lit = mix(mix(0x2a3352, 0xf4f8fb, mood.daylight), 0xf6c2a4, mood.warmth * 0.8)
  const wet = mix(lit, mix(0x3a4250, 0x9aa3ad, mood.daylight), mood.rain * 0.8)
  return [wet, mix(wet, skyTones(mood)[2] ?? wet, 0.45)]
}

/** Clouds drift right and wrap around, lit like the sky so grading leaves them alone. */
export function drawClouds(canvas: Canvas, clouds: readonly Cloud[], seconds: number, mood: Mood): void {
  const [light, shade] = cloudColor(mood)
  const span = canvas.width + 60
  for (const cloud of clouds) {
    const x = Math.round((((cloud.x + seconds * cloud.speed) % span) + span) % span) - 30
    const y = Math.round(cloud.y)
    for (const puff of cloud.puffs) {
      lightEllipse(canvas, x + puff.dx, y + puff.dy, puff.rx, puff.ry, (px, py, _under, down) => band([light, shade], down * 0.5 + 0.5, px, py, 1))
    }
  }
}
