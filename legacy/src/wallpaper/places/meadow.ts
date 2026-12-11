import { mix } from "../../core/color.ts"
import { type Canvas, createCanvas } from "../canvas.ts"
import { darkness, type Mood } from "../mood.ts"
import { band, clamp01, disc, fbm, hash, noise, pick, smoothstep } from "../paint.ts"
import { drawFireflies } from "../scenery.ts"
import type { Scene } from "../scenes.ts"
import { createTouches, type Touch } from "../touches.ts"
import { type Cloud, drawClouds, drawSky, drawStars, drawSunAndMoon, planClouds } from "./sky.ts"

const hills = [0x7d9f8c, 0x6f9480, 0x8aab97] as const
const treeTones = [0x5f8a6c, 0x4f7c5e, 0x739c7c] as const
const field = [0xb4cf7c, 0x9fc46c, 0x88b65d, 0x72a64f, 0x5e9443, 0x4c8238, 0x3e722f] as const
const bladeTones = [0x2f5e24, 0x3d6e2c, 0x4f8536, 0x67a044] as const
const petals = [0xf4f1e6, 0xf6d24f, 0xe88cb5, 0xa98ee0, 0xf2a34a] as const
const bloomTones = [0xf6f3ea, 0xf3c94a, 0xec8fb7, 0xb79cf0] as const
const wings: readonly [number, ...number[]] = [0xf08a24, 0xf4d35e, 0x5aa0e6, 0xf6f3ea, 0xe98ab8, 0xb58be8]
const seedColor = 0xf2f4ee
const fleeSeconds = 6

/** Far butterflies are specks drifting slowly near the horizon; near ones are big and quick and pass in front of the tall grass. */
const depths = [
  { reach: 14, speed: 1.4, flap: 3, band: [0.02, 0.3] },
  { reach: 26, speed: 3.2, flap: 4, band: [0.2, 0.75] },
  { reach: 40, speed: 7, flap: 5, band: [0.45, 0.95] },
] as const
type Depth = 0 | 1 | 2

type Blade = { x: number; y: number; tall: number; color: number; lean: number }
type Bloom = { x: number; y: number; stem: number; color: number }
type Butterfly = { depth: Depth; x: number; y: number; dir: number; ry: number; rate: number; phase: number; color: number }
type Seed = { x: number; y: number; speed: number; phase: number }
/** `ground` is 0 where the sky shows through; `sheen` marks the grass that turns pale when a gust passes. */
type Layout = { width: number; height: number; horizon: number; ground: Uint32Array; sheen: Uint8Array; blades: Blade[]; blooms: Bloom[]; butterflies: Butterfly[]; seeds: Seed[]; clouds: Cloud[] }

function plan(width: number, height: number): Layout {
  const horizon = Math.max(1, Math.round(height * 0.3))
  const land = createCanvas(width, height)
  const hillTop = (x: number) => horizon - Math.round(1 + fbm(x * 0.03, 1, 60) * height * 0.16)
  const sheen = new Uint8Array(width * height)
  for (let x = 0; x < width; x++) {
    for (let y = Math.max(0, hillTop(x)); y < height; y++) {
      const depth = clamp01((y - horizon) / (height - horizon))
      const patch = fbm(x * (0.03 + depth * 0.06), y * 0.14, 61) - 0.5
      land.set(x, y, y < horizon ? band(hills, 0.5 + patch * 0.6, x, y, 0.6) : band(field, depth ** 0.8 + patch * 0.3, x, y, 1.3))
      if (y > horizon && hash(x * 0.37 + y * 7.9) < 0.18 + depth * 0.25) sheen[y * width + x] = 1
    }
  }
  for (let index = 0; index < Math.round(width / 8); index++) {
    const x = hash(index + 0.13) * width
    const radius = 1 + hash(index + 0.29) * 1.6
    disc(land, x, hillTop(Math.floor(x)) - radius * 0.5, radius, (px, py, _under, dx, dy) => band(treeTones, clamp01(0.5 + (dx + dy) / (radius * 2)), px, py, 1))
  }
  const flowers = Math.round((width * (height - horizon)) / 40)
  for (let index = 0; index < flowers; index++) {
    const depth = hash(index + 0.41) ** 0.8
    const y = Math.floor(horizon + 1 + depth * (height - horizon - 1))
    const x = Math.floor(hash(index + 0.57) * width)
    const color = pick(petals, noise(x * 0.05, y * 0.05, 62) * petals.length * 1.6)
    land.set(x, y, depth < 0.35 ? mix(color, field[1], 0.4) : color)
    if (depth > 0.6 && hash(index + 0.77) > 0.5) {
      land.set(x - 1, y, color)
      land.set(x + 1, y, color)
      land.set(x, y - 1, color)
      land.set(x, y, color === 0xf6d24f ? 0xc0702a : 0xf6d24f)
    }
  }
  const reach = Math.max(3, Math.round(height * 0.3))
  const blades: Blade[] = []
  for (let x = 0; x < width; x++) {
    for (let row = 0; row < 2; row++) {
      if (hash(x * 0.91 + row * 5.3) > 0.7) continue
      const tall = 2 + Math.floor(hash(x * 1.31 + row) * Math.min(9, reach * 0.6) * (row === 0 ? 1 : 0.6))
      blades.push({ x, y: height - 1 - Math.floor(hash(x * 2.07 + row) * reach * 0.35) - row * 2, tall, color: pick(bladeTones, hash(x * 2.71 + row) * bladeTones.length), lean: (hash(x * 3.3 + row) - 0.5) * 0.8 })
    }
  }
  const bloomCount = Math.max(2, Math.round(width / 26))
  const blooms = Array.from({ length: bloomCount }, (_, index): Bloom => ({
    x: (index + 0.3 + hash(index + 0.61) * 0.4) * (width / bloomCount),
    y: height - 1 - Math.floor(hash(index + 0.63) * 2),
    stem: Math.max(3, Math.round(reach * (0.5 + hash(index + 0.65) * 0.5))),
    color: pick(bloomTones, index * 3 + 1),
  }))
  const counts: Record<Depth, number> = { 0: Math.max(2, Math.round(width / 40)), 1: Math.max(2, Math.round(width / 45)), 2: Math.max(1, Math.round(width / 90)) }
  const butterflies: Butterfly[] = []
  for (const depth of [0, 1, 2] as const) {
    const [from, to] = depths[depth].band
    for (let index = 0; index < counts[depth]; index++) {
      const seed = depth * 37 + index
      butterflies.push({
        depth,
        x: hash(seed + 0.15) * (width + 40),
        y: horizon + (from + hash(seed + 0.35) * (to - from)) * (height - horizon),
        dir: hash(seed + 0.45) > 0.5 ? 1 : -1,
        ry: (1 + hash(seed + 0.75) * 3) * (1 + depth * 0.6),
        rate: 0.25 + hash(seed + 0.95) * 0.35,
        phase: hash(seed + 0.05) * 100,
        color: pick(wings, seed),
      })
    }
  }
  const seeds = Array.from({ length: Math.max(3, Math.round(width / 16)) }, (_, index): Seed => ({
    x: hash(index + 0.71) * width,
    y: horizon * 0.6 + hash(index + 0.73) * (height - horizon * 0.6) * 0.8,
    speed: 2 + hash(index + 0.77) * 4,
    phase: hash(index + 0.79) * 50,
  }))
  return { width, height, horizon, ground: land.pixels, sheen, blades, blooms, butterflies, seeds, clouds: planClouds(width, height, 0.04, 0.18) }
}

/** How hard the wind blows at a column: gusts roll across the field from left to right. */
const gust = (x: number, seconds: number) => smoothstep(Math.sin(x * 0.045 - seconds * 1.1 + Math.sin(seconds * 0.17) * 2) * 0.5 + 0.5) * (0.6 + 0.4 * Math.sin(seconds * 0.31))

/** The grass a gust passes over turns its pale undersides up, in two steps so few cells change at once. */
function drawSheen(canvas: Canvas, layout: Layout, seconds: number): void {
  const { width, height, horizon, sheen } = layout
  for (let x = 0; x < width; x++) {
    const lift = Math.round(gust(x, seconds) * 2) / 2
    if (lift <= 0) continue
    for (let y = horizon + 1; y < height; y++) {
      if (sheen[y * width + x] === 0) continue
      canvas.set(x, y, mix(canvas.get(x, y), 0xe4f0b0, lift * 0.32))
    }
  }
}

function drawBlades(canvas: Canvas, layout: Layout, seconds: number): void {
  for (const blade of layout.blades) {
    const wind = Math.round(gust(blade.x, seconds) * 2.2 + Math.sin(seconds * 0.9 + blade.x * 0.2) * 0.5)
    for (let step = 0; step < blade.tall; step++) {
      const share = step / blade.tall
      canvas.set(blade.x + Math.round((blade.lean + wind) * share * share * 1.6), blade.y - step, share > 0.7 ? mix(blade.color, 0xb8d880, 0.3) : blade.color)
    }
  }
}

function drawBlooms(canvas: Canvas, layout: Layout, seconds: number): void {
  for (const bloom of layout.blooms) {
    const wind = gust(bloom.x, seconds) * 2.4 + Math.sin(seconds * 0.8 + bloom.x) * 0.4
    let x = bloom.x
    for (let step = 0; step < bloom.stem; step++) {
      x = bloom.x + wind * (step / bloom.stem) ** 2
      canvas.set(x, bloom.y - step, 0x3d6e2c)
    }
    const top = bloom.y - bloom.stem
    for (const [dx, dy] of [[-1, 0], [1, 0], [0, -1], [0, 1], [-1, -1], [1, -1], [-2, 0], [2, 0]] as const) canvas.set(x + dx, top + dy, dy === -1 && dx !== 0 ? mix(bloom.color, 0xffffff, 0.3) : bloom.color)
    canvas.set(x, top, bloom.color === 0xf3c94a ? 0xb8642a : 0xf3c94a)
  }
}

function drawSeeds(canvas: Canvas, layout: Layout, seconds: number): void {
  const span = layout.width + 10
  for (const seed of layout.seeds) {
    const x = ((((seed.x + seconds * seed.speed * (0.5 + gust(seed.x, seconds))) % span) + span) % span) - 5
    const y = seed.y + Math.sin(seconds * 0.7 + seed.phase) * 3
    canvas.set(x, y, mix(canvas.get(x, y), seedColor, 0.8))
  }
}

/** How far the clicks have pushed a butterfly: away from each click, quickly, then drifting back on course. */
function fled(x: number, y: number, reach: number, touches: Touch[]): readonly [number, number, boolean] {
  let dx = 0
  let dy = 0
  let fear = false
  for (const touch of touches) {
    const away = Math.hypot(x - touch.x, (y - touch.y) * 1.6)
    if (away > reach) continue
    const push = (touch.age < 0.6 ? smoothstep(touch.age / 0.6) : 1 - smoothstep((touch.age - 0.6) / (fleeSeconds - 0.6))) * (1 - away / reach) * reach
    const angle = away < 0.5 ? -Math.PI / 2 : Math.atan2(y - touch.y, x - touch.x)
    dx += Math.cos(angle) * push * 1.3
    dy += Math.sin(angle) * push * 0.6 - push * 0.5
    fear ||= touch.age < 1.5
  }
  return [dx, dy, fear]
}

function where(fly: Butterfly, layout: Layout, seconds: number, touches: Touch[]) {
  const { speed, reach, flap } = depths[fly.depth]
  const span = layout.width + 40
  const time = seconds * fly.rate + fly.phase
  const surge = 0.6 + 0.4 * Math.sin(time * 0.7)
  const travel = fly.x + fly.dir * seconds * speed * surge + Math.sin(time * 1.3) * 6
  const baseX = (((travel % span) + span) % span) - 20
  const baseY = fly.y + Math.sin(time * 1.9 + 1) * fly.ry + Math.sin(seconds * 6 + fly.phase) * (0.4 + fly.depth * 0.3)
  const [dx, dy, fear] = fled(baseX, baseY, reach, touches)
  const beat = Math.floor(seconds * (fear ? flap * 2.5 : flap) + fly.phase) % 4
  return { x: Math.round(baseX + dx), y: Math.round(Math.max(2, Math.min(layout.height - 1, baseY + dy))), beat }
}

type Wing = readonly [dx: number, dy: number, tone: number]

/**
 * Reads a wing picture into pixels around the body, which sits at the bottom of the middle column. `0` is the wing,
 * `1` its shade, `2` its pale tip, `.` empty.
 */
function wingsFrom(rows: readonly string[]): Wing[] {
  const middle = Math.floor((rows[0]?.length ?? 1) / 2)
  return rows.flatMap((row, y) => [...row].flatMap((cell, x): Wing[] => (cell === "." ? [] : [[x - middle, y - rows.length + 1, Number(cell)]])))
}

/** Wing pictures for each beat at each depth: open, half, shut, half. */
const shapes: Record<Depth, readonly (readonly Wing[])[]> = {
  0: [wingsFrom(["0.0"]), wingsFrom(["0.0", "..."]), wingsFrom([".0.", "..."]), wingsFrom(["0.0", "..."])],
  1: [wingsFrom(["2...2", "00.00", ".1.1."]), wingsFrom([".2.2.", ".0.0.", ".1.1."]), wingsFrom(["..2..", "..0..", "....."]), wingsFrom([".2.2.", ".0.0.", ".1.1."])],
  2: [
    wingsFrom([".22.....22.", "2000...0002", ".0000.0000.", "..110.011..", "..11...11..", "..........."]),
    wingsFrom(["..22...22..", "...00.00...", "...00.00...", "....1.1....", "..........."]),
    wingsFrom(["2", "0", "0", "0", "."]),
    wingsFrom(["..22...22..", "...00.00...", "...00.00...", "....1.1....", "..........."]),
  ],
}

function drawButterflies(canvas: Canvas, layout: Layout, seconds: number, touches: Touch[], depth: Depth): void {
  const haze = depth === 0 ? 0.35 : 0
  for (const fly of layout.butterflies) {
    if (fly.depth !== depth) continue
    const { x, y, beat } = where(fly, layout, seconds, touches)
    const tones = [fly.color, mix(fly.color, 0x1c1a24, 0.4), mix(fly.color, 0xffffff, 0.35)].map((tone) => mix(tone, 0xc8dcc0, haze))
    for (const [dx, dy, tone] of shapes[depth][beat] ?? []) canvas.set(x + dx, y + dy, tones[tone] ?? fly.color)
    for (let segment = 0; segment < depth + (depth === 2 ? 2 : 0); segment++) canvas.set(x, y - segment, 0x2a2430)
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

/**
 * A field worked out once per size, painted far to near: small butterflies far off, gusts rolling through the grass,
 * then tall grass and flowers up front with the nearest butterflies passing before them. Fireflies take over at
 * night. A click scatters the butterflies.
 */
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
      drawClouds(canvas, layout.clouds, seconds, mood)
      for (let at = 0; at < ground.length; at++) {
        const pixel = ground[at] ?? 0
        if (pixel !== 0) canvas.pixels[at] = pixel
      }
      drawSheen(canvas, layout, seconds)
      shown = touches.at(seconds)
      const flying = mood.daylight > 0.35 && mood.rain < 0.5
      if (flying) {
        drawButterflies(canvas, layout, seconds, shown, 0)
        drawButterflies(canvas, layout, seconds, shown, 1)
      }
      drawBlades(canvas, layout, seconds)
      drawBlooms(canvas, layout, seconds)
      if (flying) drawButterflies(canvas, layout, seconds, shown, 2)
      if (mood.rain < 0.5) drawSeeds(canvas, layout, seconds)
    },
    lights: (canvas, seconds, mood) => {
      drawFireflies(canvas, seconds, mood)
      drawSparks(canvas, shown, mood)
    },
  }
}
