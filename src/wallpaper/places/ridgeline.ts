import { mix } from "../../core/color.ts"
import type { Canvas } from "../canvas.ts"
import type { Mood } from "../mood.ts"
import { band, clamp01, fbm, hash, noise } from "../paint.ts"
import type { Scene } from "../scenes.ts"
import { createTouches } from "../touches.ts"
import { drawSky, drawStars, drawSunAndMoon, lightEllipse, skyTones } from "./sky.ts"

type Range = { top: number; rise: number; scale: number; tones: [lit: number, shade: number, haze: number]; snow: number | null; trees: boolean }

const ranges: Range[] = [
  { top: 0.5, rise: 0.3, scale: 0.016, tones: [0xaab9d8, 0x8f9fc4, 0xc6d2e8], snow: 0xf2f6fb, trees: false },
  { top: 0.64, rise: 0.22, scale: 0.028, tones: [0x6a7fa6, 0x55678f, 0x8fa2c4], snow: null, trees: false },
  { top: 0.76, rise: 0.14, scale: 0.05, tones: [0x4b6b6c, 0x3b5759, 0x6f8c8c], snow: null, trees: true },
  { top: 0.88, rise: 0.09, scale: 0.08, tones: [0x335a3f, 0x264a33, 0x46704e], snow: null, trees: true },
]
const pine = [0x1d3a2a, 0x16301f] as const
const flight = 4
const flockEvery = 41

type Cloud = { x: number; y: number; speed: number; puffs: { dx: number; dy: number; rx: number; ry: number }[] }
type Layout = { width: number; height: number; horizon: number; land: Uint32Array; clouds: Cloud[] }

const SKY = 0

function ridgeHeight(range: Range, index: number, x: number, height: number): number {
  const peaks = 1 - Math.abs(fbm(x * range.scale, index * 7.3, 30 + index) - 0.5) * 2
  return Math.round(height * (range.top - range.rise * peaks ** 2.2) + (noise(x * 0.25, index, 40) - 0.5) * 0.8)
}

function plan(width: number, height: number): Layout {
  const land = new Uint32Array(width * height)
  ranges.forEach((range, index) => {
    const tops = Array.from({ length: width + 4 }, (_, x) => ridgeHeight(range, index, x - 1, height))
    for (let x = 0; x < width; x++) {
      const top = tops[x + 1] ?? height
      const facing = (tops[x + 3] ?? top) - (tops[Math.max(0, x - 1)] ?? top)
      const depth = height * range.rise * 1.3
      for (let y = Math.max(0, top); y < height; y++) {
        const below = (y - top) / depth
        const lit = facing > 0 || (facing === 0 && hash(x + y * 0.37 + index) > 0.5)
        let color = band([lit ? range.tones[0] : range.tones[1], range.tones[2]], clamp01((below - 0.4) * 2.2), x, y, 1)
        if (range.snow !== null && y - top < 3 + noise(x * 0.3, index, 50) * 3 && top < height * (range.top - range.rise * 0.7)) color = lit ? range.snow : mix(range.snow, range.tones[1], 0.35)
        land[y * width + x] = color
      }
    }
    if (!range.trees) return
    for (let x = 0; x < width; x += 2 + Math.floor(hash(x * 1.7 + index) * 3)) {
      const base = (tops[x + 1] ?? height) + 1
      const tall = 2 + Math.floor(hash(x * 3.1 + index) * (index === 3 ? 5 : 3))
      for (let step = 0; step < tall; step++) {
        const half = Math.floor((step / tall) * 1.6)
        for (let dx = -half; dx <= half; dx++) {
          const px = x + dx
          const py = base - tall + step
          if (px >= 0 && px < width && py >= 0 && py < height) land[py * width + px] = dx > 0 ? (pine[1] ?? 0) : pine[0]
        }
      }
    }
  })
  const horizon = Math.max(1, Math.round(height * ((ranges[0]?.top ?? 0.5) + 0.02)))
  const clouds = Array.from({ length: Math.max(2, Math.round(width / 38)) }, (_, index): Cloud => {
    const size = 2 + hash(index + 0.4) * 3
    return {
      x: hash(index + 0.1) * (width + 60),
      y: (0.06 + hash(index + 0.2) * 0.22) * height,
      speed: 0.25 + hash(index + 0.3) * 0.5,
      puffs: Array.from({ length: 3 + Math.floor(hash(index + 0.5) * 4) }, (_, puff) => ({
        dx: (hash(index * 9 + puff + 0.6) - 0.5) * size * 5,
        dy: (hash(index * 9 + puff + 0.7) - 0.5) * size * 0.8,
        rx: size * (1 + hash(index * 9 + puff + 0.8)),
        ry: size * (0.5 + hash(index * 9 + puff + 0.9) * 0.4),
      })),
    }
  })
  return { width, height, horizon, land, clouds }
}

function cloudColor(mood: Mood): readonly [light: number, shade: number] {
  const lit = mix(mix(0x2a3352, 0xf4f8fb, mood.daylight), 0xf6c2a4, mood.warmth * 0.8)
  const wet = mix(lit, mix(0x3a4250, 0x9aa3ad, mood.daylight), mood.rain * 0.8)
  return [wet, mix(wet, skyTones(mood)[2] ?? wet, 0.45)]
}

function drawClouds(canvas: Canvas, layout: Layout, seconds: number, mood: Mood): void {
  const [light, shade] = cloudColor(mood)
  const span = layout.width + 60
  for (const cloud of layout.clouds) {
    const x = Math.round((((cloud.x + seconds * cloud.speed) % span) + span) % span) - 30
    const y = Math.round(cloud.y)
    for (const puff of cloud.puffs) {
      lightEllipse(canvas, x + puff.dx, y + puff.dy, puff.rx, puff.ry, (px, py, _under, down) => band([light, shade], down * 0.5 + 0.5, px, py, 1))
    }
  }
}

function drawBird(canvas: Canvas, x: number, y: number, flap: boolean, color: number): void {
  canvas.set(x, y, color)
  canvas.set(x - 1, flap ? y - 1 : y, color)
  canvas.set(x + 1, flap ? y - 1 : y, color)
}

function drawFlight(canvas: Canvas, x: number, y: number, age: number, color: number): void {
  for (let bird = 0; bird < 3; bird++) {
    const lag = bird * 0.18
    if (age < lag) continue
    const time = age - lag
    const flap = Math.floor(time * 7 + bird) % 2 === 0
    drawBird(canvas, Math.round(x + bird * 2 + time * 14), Math.round(y - bird + -time * 7 + Math.sin(time * 5 + bird) * 0.6), flap, color)
  }
}

/** Ranges worked out once per size under a sky that follows the clock, with drifting clouds. A click puts up birds. */
export function createRidgeline(): Scene {
  let layout: Layout | null = null
  const birds = createTouches(flight)
  return {
    id: "ridgeline",
    name: "Ridgeline",
    weather: "snow",
    touch: (x, y) => birds.add(x, y),
    busy: () => birds.busy,
    draw: (canvas, seconds, mood) => {
      if (!layout || layout.width !== canvas.width || layout.height !== canvas.height) layout = plan(canvas.width, canvas.height)
      const { land, horizon } = layout
      drawSky(canvas, { top: 0, horizon }, mood)
      drawStars(canvas, horizon, seconds, mood)
      drawSunAndMoon(canvas, horizon, mood)
      drawClouds(canvas, layout, seconds, mood)
      for (let at = 0; at < land.length; at++) {
        const ground = land[at] ?? SKY
        if (ground !== SKY) canvas.pixels[at] = ground
      }
      const ink = mix(0x10141c, 0x2a3140, mood.daylight)
      const round = Math.floor(seconds / flockEvery)
      const flockAge = seconds - round * flockEvery - 6
      if (flockAge >= 0 && flockAge < flight) drawFlight(canvas, Math.round(hash(round + 0.2) * canvas.width * 0.5), Math.round(horizon * (0.5 + hash(round + 0.4) * 0.4)), flockAge, ink)
      for (const touch of birds.at(seconds)) drawFlight(canvas, touch.x, touch.y, touch.age, ink)
    },
  }
}
