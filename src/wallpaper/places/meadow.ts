import { mix } from "../../core/color.ts"
import { type Canvas, createCanvas } from "../canvas.ts"
import { darkness, type Mood } from "../mood.ts"
import { band, clamp01, disc, fbm, hash, noise, pick, smoothstep } from "../paint.ts"
import { drawFireflies } from "../scenery.ts"
import type { Scene } from "../scenes.ts"
import { createTouches, type Touch } from "../touches.ts"
import { drawSky, drawStars, drawSunAndMoon } from "./sky.ts"

const hills = [0x7ea86a, 0x6b9a5c, 0x8fb579] as const
const treeTones = [0x3f6b45, 0x2f5a38, 0x568257] as const
const field = [0xa9c96f, 0x93bd62, 0x7eae55, 0x699d48, 0x568c3d, 0x467a33] as const
const bladeTones = [0x3d6e2c, 0x4f8536, 0x67a044, 0x83b857] as const
const petals = [0xf4f1e6, 0xf6d24f, 0xe88cb5, 0xa98ee0, 0xf2a34a] as const
const wings: readonly [number, ...number[]] = [0xf08a24, 0xf4d35e, 0x5aa0e6, 0xf6f3ea, 0xe98ab8, 0xb58be8]
const fleeSeconds = 6
const fleeReach = 34

type Flower = { x: number; y: number; color: number; big: boolean }
type Blade = { x: number; y: number; tall: number; color: number; lean: number }
type Butterfly = { x: number; y: number; rx: number; ry: number; rate: number; phase: number; color: number }
/** `ground` is 0 where the sky shows through. */
type Layout = { width: number; height: number; horizon: number; ground: Uint32Array; blades: Blade[]; butterflies: Butterfly[] }

function plan(width: number, height: number): Layout {
  const horizon = Math.max(1, Math.round(height * 0.34))
  const land = createCanvas(width, height)
  const hillTop = (x: number) => horizon - Math.round(2 + fbm(x * 0.025, 1, 60) * height * 0.12)
  for (let x = 0; x < width; x++) {
    for (let y = Math.max(0, hillTop(x)); y < height; y++) {
      const depth = clamp01((y - horizon) / (height - horizon))
      const patch = fbm(x * 0.06, y * 0.14, 61) - 0.5
      land.set(x, y, y < horizon ? band(hills, 0.5 + patch, x, y, 1.2) : band(field, depth + patch * 0.35, x, y, 1.3))
    }
  }
  for (let index = 0; index < Math.round(width / 9); index++) {
    const x = hash(index + 0.13) * width
    const radius = 1.5 + hash(index + 0.29) * 2.2
    disc(land, x, hillTop(Math.floor(x)) - radius * 0.6, radius, (px, py, _under, dx, dy) => band(treeTones, clamp01(0.5 + (dx + dy) / (radius * 2)), px, py, 1))
  }
  const flowers = Math.round((width * (height - horizon)) / 42)
  for (let index = 0; index < flowers; index++) {
    const depth = hash(index + 0.41) ** 0.7
    const y = Math.floor(horizon + 1 + depth * (height - horizon - 1))
    const x = Math.floor(hash(index + 0.57) * width)
    const flower: Flower = { x, y, color: pick(petals, noise(x * 0.05, y * 0.05, 62) * petals.length * 1.6), big: depth > 0.55 && hash(index + 0.77) > 0.5 }
    paintFlower(land, flower)
  }
  const blades: Blade[] = []
  const reach = Math.max(2, Math.round(height * 0.24))
  for (let x = 0; x < width; x++) {
    if (hash(x * 0.91) > 0.62) continue
    const tall = 2 + Math.floor(hash(x * 1.31) * Math.min(6, reach * 0.5))
    blades.push({ x, y: height - 1 - Math.floor(hash(x * 2.07) * reach * 0.4), tall, color: pick(bladeTones, hash(x * 2.71) * bladeTones.length), lean: (hash(x * 3.3) - 0.5) * 0.8 })
  }
  const butterflies = Array.from({ length: Math.max(3, Math.round((width * height) / 1400)) }, (_, index): Butterfly => ({
    x: (0.08 + hash(index + 0.15) * 0.84) * width,
    y: horizon + (-0.1 + hash(index + 0.35) * 0.65) * (height - horizon),
    rx: 6 + hash(index + 0.55) * 16,
    ry: 2 + hash(index + 0.75) * 5,
    rate: 0.12 + hash(index + 0.95) * 0.2,
    phase: hash(index + 0.05) * 100,
    color: pick(wings, index),
  }))
  return { width, height, horizon, ground: land.pixels, blades, butterflies }
}

function paintFlower(land: Canvas, flower: Flower): void {
  const put = (x: number, y: number, color: number) => land.set(x, y, color)
  if (!flower.big) return put(flower.x, flower.y, flower.color)
  put(flower.x, flower.y + 1, 0x3d6e2c)
  put(flower.x - 1, flower.y, flower.color)
  put(flower.x + 1, flower.y, flower.color)
  put(flower.x, flower.y - 1, flower.color)
  put(flower.x, flower.y, flower.color === 0xf6d24f ? 0xc0702a : 0xf6d24f)
}

function drawBlades(canvas: Canvas, layout: Layout, seconds: number): void {
  for (const blade of layout.blades) {
    const wind = Math.round(Math.sin(seconds * 0.8 + blade.x * 0.06) * 1.1 + Math.sin(seconds * 0.23 + blade.x * 0.013) * 0.6)
    for (let step = 0; step < blade.tall; step++) {
      const share = step / blade.tall
      const x = blade.x + Math.round((blade.lean + wind) * share * share * 1.5)
      canvas.set(x, blade.y - step, share > 0.7 ? mix(blade.color, 0xb8d880, 0.25) : blade.color)
    }
  }
}

/** How far the clicks have pushed a butterfly: away from each click, quickly, then drifting home again. */
function fled(x: number, y: number, touches: Touch[]): readonly [number, number, number] {
  let dx = 0
  let dy = 0
  let fear = 0
  for (const touch of touches) {
    const away = Math.hypot(x - touch.x, (y - touch.y) * 1.6)
    if (away > fleeReach) continue
    const push = (touch.age < 0.7 ? smoothstep(touch.age / 0.7) : 1 - smoothstep((touch.age - 0.7) / (fleeSeconds - 0.7))) * (1 - away / fleeReach) * fleeReach
    const angle = away < 0.5 ? -Math.PI / 2 : Math.atan2(y - touch.y, x - touch.x)
    dx += Math.cos(angle) * push * 1.2
    dy += Math.sin(angle) * push * 0.6 - push * 0.4
    fear = Math.max(fear, touch.age < 1.5 ? 1 : 0)
  }
  return [dx, dy, fear]
}

function drawButterflies(canvas: Canvas, layout: Layout, seconds: number, touches: Touch[]): void {
  for (const fly of layout.butterflies) {
    const time = seconds * fly.rate + fly.phase
    const homeX = fly.x + Math.sin(time) * fly.rx + Math.sin(time * 2.3) * fly.rx * 0.35
    const homeY = fly.y + Math.sin(time * 1.7 + 1) * fly.ry + Math.sin(seconds * 7 + fly.phase) * 0.6
    const [dx, dy, fear] = fled(homeX, homeY, touches)
    const x = Math.round(Math.max(2, Math.min(layout.width - 3, homeX + dx)))
    const y = Math.round(Math.max(2, Math.min(layout.height - 1, homeY + dy)))
    const open = Math.floor(seconds * (fear ? 10 : 4) + fly.phase) % 2 === 0
    const dark = mix(fly.color, 0x1c1a24, 0.45)
    canvas.set(x, y, 0x2a2430)
    if (open) {
      for (const side of [-1, 1]) {
        canvas.set(x + side, y - 1, fly.color)
        canvas.set(x + side * 2, y - 1, fly.color)
        canvas.set(x + side * 2, y - 2, mix(fly.color, 0xffffff, 0.3))
        canvas.set(x + side, y, dark)
      }
    } else {
      canvas.set(x, y - 1, fly.color)
      canvas.set(x, y - 2, mix(fly.color, 0xffffff, 0.3))
    }
  }
}

function drawSparks(canvas: Canvas, touches: Touch[], mood: Mood): void {
  const dark = darkness(mood, 0.45)
  if (dark <= 0) return
  for (const touch of touches) {
    for (let spark = 0; spark < 4; spark++) {
      const rise = touch.age * (3 + spark)
      const blink = Math.max(0, Math.sin(touch.age * 3 + spark * 1.7)) * (1 - touch.age / fleeSeconds) * dark
      canvas.light(touch.x + Math.sin(touch.age * 1.3 + spark * 2) * (2 + spark), touch.y - rise, mix(0x1a2a20, 0xfff6a8, blink))
    }
  }
}

/** A field worked out once per size, grass swaying in the wind and butterflies by day, fireflies by night. A click scatters the butterflies. */
export function createMeadow(): Scene {
  let layout: Layout | null = null
  const touches = createTouches(fleeSeconds)
  let shown: Touch[] = []
  return {
    id: "meadow",
    name: "Meadow",
    touch: (x, y) => touches.add(x, y),
    busy: () => touches.busy,
    draw: (canvas, seconds, mood) => {
      if (!layout || layout.width !== canvas.width || layout.height !== canvas.height) layout = plan(canvas.width, canvas.height)
      const { ground, horizon } = layout
      drawSky(canvas, { top: 0, horizon }, mood)
      drawStars(canvas, horizon, seconds, mood)
      drawSunAndMoon(canvas, horizon, mood)
      for (let at = 0; at < ground.length; at++) {
        const pixel = ground[at] ?? 0
        if (pixel !== 0) canvas.pixels[at] = pixel
      }
      drawBlades(canvas, layout, seconds)
      shown = touches.at(seconds)
      if (mood.daylight > 0.35 && mood.rain < 0.5) drawButterflies(canvas, layout, seconds, shown)
    },
    lights: (canvas, seconds, mood) => {
      drawFireflies(canvas, seconds, mood)
      drawSparks(canvas, shown, mood)
    },
  }
}
