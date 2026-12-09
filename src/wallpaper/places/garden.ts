import { mix } from "../../core/color.ts"
import type { Canvas } from "../canvas.ts"
import type { Mood } from "../mood.ts"
import { band, fbm, hash } from "../paint.ts"
import type { Layout, Place } from "../pond.ts"
import { drawFern, drawFireflies, drawPad, drawStone, type Frond, fernShadow, type Pad, type Shore, type Stone, shoreline } from "../scenery.ts"

type GardenLayout = Layout & Shore & {
  /** The bank's colour, 0 over the water. */
  bank: Uint32Array
  /** How deep the water looks, before the light moving across it. */
  shade: Float64Array
  murk: Float64Array
  rocks: Stone[]
  ferns: Frond[]
  flowers: { x: number; y: number }[]
  pads: (Pad & { lotus: boolean })[]
}

const water = [0x061514, 0x0a2221, 0x0f312e, 0x15403b, 0x1d5049] as const
const ground = [0x0f1f0d, 0x172d13, 0x21401a, 0x2e5622, 0x3f6e2c] as const
const rock = [0x2a2522, 0x463d35, 0x6a5e50, 0x938571, 0xbcae96] as const
const fern = [0x2f6a2a, 0x4e9a3a, 0x7cc452] as const
const padTones = [0x1f5a26, 0x2f7a30, 0x45a040, 0x7ccf5c] as const
const lotusPetals = [[0, -2, 0xfdf6f2], [-1, -1, 0xfbe0e8], [1, -1, 0xf7c9d6], [-2, 0, 0xfdf6f2], [2, 0, 0xf2b6c6], [-1, 1, 0xf7d2dc], [1, 1, 0xeaa8bb], [0, 1, 0xf2c0cd], [-1, 0, 0xffffff], [1, 0, 0xf9e3ea], [0, -1, 0xffffff]] as const
const marigoldBeds = [[0.06, 0.82, 9], [0.94, 0.16, 9], [0.4, 0.06, 5], [0.72, 0.94, 6]] as const

function plan(width: number, height: number): GardenLayout {
  const shore = shoreline(width, height, 11, { top: [2, 5], bottom: [2, 4.5], corner: 9 })
  const { shoreAt } = shore
  const rocks: Stone[] = []
  const rockCount = Math.max(3, Math.round(width / 26))
  for (let index = 0; index < rockCount; index++) {
    const x = ((index + 0.3 + hash(index + 1) * 0.4) / rockCount) * width
    const [high, low] = shoreAt(x)
    rocks.push({ x, y: index % 2 === 0 ? high + 0.5 : low - 0.5, rx: 4 + hash(index + 9) * 3.5, ry: 2.6 + hash(index + 13) * 1.6, seed: index })
  }
  const [midHigh, midLow] = shoreAt(width * 0.62)
  rocks.push({ x: width * 0.62, y: (midHigh + midLow) / 2 + 3, rx: 2.6, ry: 1.8, seed: 99 })
  const ferns = Array.from({ length: Math.round(width / 9) }, (_, index): Frond => {
    const x = hash(index + 300) * width
    const onTop = hash(index + 330) > 0.5
    const [high, low] = shoreAt(x)
    return { x, y: onTop ? high - 2 : low + 2, angle: (onTop ? Math.PI / 2 : -Math.PI / 2) + (hash(index + 360) - 0.5) * 1.3, length: 6 + hash(index + 390) * 6, seed: index }
  })
  const flowers = marigoldBeds.flatMap(([fx, fy, count]) =>
    Array.from({ length: count }, (_, index) => {
      const x = fx * width + (hash(fx * 90 + index) - 0.5) * 12
      const [high, low] = shoreAt(x)
      const jitter = (hash(fy * 70 + index) - 0.5) * 5
      return { x, y: fy < 0.5 ? Math.min(high - 1.5, fy * height + jitter) : Math.max(low + 1.5, fy * height + jitter) }
    }),
  )
  const pads = Array.from({ length: Math.max(4, Math.round(width / 22)) }, (_, index) => {
    const x = 8 + hash(index + 500) * (width - 16)
    const [high, low] = shoreAt(x)
    const nearTop = hash(index + 520) > 0.5
    const y = nearTop ? high + 4 + hash(index + 540) * 4 : low - 4 - hash(index + 540) * 4
    return { x, y, radius: 2.4 + hash(index + 560) * 2.8, notch: hash(index + 580) * Math.PI * 2, lotus: index === 1 || index === 4 }
  })
  const bank = new Uint32Array(width * height)
  const shade = new Float64Array(width * height)
  const murk = new Float64Array(width * height)
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const at = y * width + x
      const [high, low] = shoreAt(x)
      if (y >= high && y < low) {
        shade[at] = Math.min(1, Math.min(y - high, low - 1 - y) / 7) * 0.7
        murk[at] = (fbm(x * 0.03, y * 0.08, 5) - 0.5) * 0.3
        continue
      }
      const away = y < high ? high - y : y - low + 1
      bank[at] = band(ground, (fbm(x * 0.25, y * 0.45, 21) + (y < high ? 0.08 : -0.04)) * 0.9 + Math.min(away, 4) * 0.04 - 0.1, x, y, 1)
    }
  }
  return { width, height, ...shore, bank, shade, murk, rocks, ferns, flowers, pads }
}

function under(canvas: Canvas, seconds: number, _mood: Mood, layout: GardenLayout): void {
  for (let y = 0; y < canvas.height; y++) {
    for (let x = 0; x < canvas.width; x++) {
      const at = y * canvas.width + x
      const bank = layout.bank[at] ?? 0
      if (bank) {
        canvas.set(x, y, bank)
        continue
      }
      const light = fbm(x * 0.06 - seconds * 0.03, y * 0.12 + seconds * 0.02, 41)
      canvas.set(x, y, band(water, (layout.shade[at] ?? 0) + (light > 0.62 ? 0.25 : 0) + (layout.murk[at] ?? 0), x, y, 0.7))
    }
  }
}

const onWater = (layout: GardenLayout, strength: number) => (x: number, y: number, color: number) => (layout.inWater(x, y) ? mix(color, 0x020a08, strength) : color)

function surface(canvas: Canvas, seconds: number, mood: Mood, layout: GardenLayout): void {
  const shade = { dx: 1.5, dy: 2, paint: onWater(layout, 0.5) }
  const night = 1 - mood.daylight
  for (const pad of layout.pads) {
    const drifting = { ...pad, x: pad.x + Math.sin(seconds * 0.1 + pad.notch) * 0.6 }
    drawPad(canvas, drifting, padTones, shade)
    if (!pad.lotus) continue
    for (const [dx, dy, color] of lotusPetals) {
      if (night > 0.3) canvas.light(drifting.x + dx, drifting.y + dy, mix(color, 0x6a5c88, 0.55))
      else canvas.set(drifting.x + dx, drifting.y + dy, color)
    }
    canvas.light(drifting.x, drifting.y, night > 0.3 ? 0xffe08a : 0xffd24a)
  }
}

function drawMarigold(canvas: Canvas, x: number, y: number): void {
  canvas.set(x - 1, y + 1, 0x234a1a)
  canvas.set(x + 1, y + 1, 0x2d5a20)
  canvas.set(x, y, 0xf08a24)
  canvas.set(x + 1, y, 0xf08a24)
  canvas.set(x, y + 1, 0xb8560f)
  canvas.set(x + 1, y + 1, 0xb8560f)
  canvas.set(x, y - 1, 0xffc24a)
  canvas.set(x - 1, y, 0xffc24a)
}

function top(canvas: Canvas, seconds: number, mood: Mood, layout: GardenLayout): void {
  const wet = layout.inWater
  for (const stone of layout.rocks) drawStone(canvas, stone, rock, { moss: [0x3b6a2a, 0x5a8f38], wet, tint: 0x0c2a28, foam: 0xb8e0d0, shadow: onWater(layout, 0.5) })
  for (const frond of layout.ferns) drawFern(canvas, frond, seconds, fern, fernShadow(canvas, wet, 0.45))
  for (const frond of layout.ferns) drawFern(canvas, frond, seconds, fern)
  for (const { x, y } of layout.flowers) drawMarigold(canvas, x, y)
  drawFireflies(canvas, seconds, mood)
}

export const garden: Place<GardenLayout> = {
  id: "garden",
  name: "Stone garden",
  fish: "koi",
  plan,
  under,
  offset: () => [2, 3],
  shadow: (layout, x, y, color) => onWater(layout, 0.5)(x, y, color),
  sink: (_layout, _x, _y, deep) => [0x0c2a28, 0.05 + deep * 0.3],
  wet: (layout, x, y) => layout.inWater(x, y),
  surface,
  top,
}
