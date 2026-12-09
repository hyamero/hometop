import { mix } from "../../core/color.ts"
import type { Canvas } from "../canvas.ts"
import type { Mood } from "../mood.ts"
import { band, fbm, hash } from "../paint.ts"
import type { Layout, Place } from "../pond.ts"
import { type Shore, shoreline } from "../scenery.ts"

const bank = 0
const hole = 1
const rim = 2
const powder = 3
const clear = 4
const crack = 5

type Bough = { ox: number; oy: number; angle: number; length: number; seed: number }
type FrozenLayout = Layout & Shore & {
  base: Uint32Array
  ice: Uint32Array
  kind: Uint8Array
  boughs: Bough[]
}

const water = [0x040a12, 0x07121c, 0x0b1a26, 0x0f2230] as const
const drift = [0x8296ae, 0xa2b4c8, 0xc2d0de, 0xdee8f2, 0xf4f8fc] as const
const powderTones = [0xc2d0de, 0xdee8f2, 0xf4f8fc] as const
const clearTones = [0x86aec6, 0x9cc0d4, 0xb4d2e2] as const
const needles = [0x14281c, 0x1e3a28, 0x2c5236, 0x3e6a44] as const
const snowOnNeedles = [0xc8d4e2, 0xe8f0f8, 0xffffff] as const

function plan(width: number, height: number): FrozenLayout {
  const shore = shoreline(width, height, 91, { top: [2, 5], bottom: [2, 4.5], corner: 10 })
  const { box } = shore
  const holes = [
    { x: width * 0.6, y: box.y + box.height * 0.5, rx: width * 0.15, ry: box.height * 0.36 },
    { x: width * 0.2, y: box.y + box.height * 0.62, rx: width * 0.06, ry: box.height * 0.2 },
  ]
  const openAt = (x: number, y: number) => Math.max(...holes.map((open) => 1 - ((x - open.x) / open.rx) ** 2 - ((y - open.y) / open.ry) ** 2)) + (fbm(x * 0.12, y * 0.25, 92) - 0.5) * 0.5
  const base = new Uint32Array(width * height)
  const ice = new Uint32Array(width * height)
  const kind = new Uint8Array(width * height)
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const at = y * width + x
      const [high, low] = shore.shoreAt(x)
      if (y < high || y >= low) {
        const away = y < high ? high - y : y - low + 1
        let color = band(drift, 0.55 + fbm(x * 0.12, y * 0.25, 93) * 0.45, x, y, 1)
        if (away <= 1.5) color = fbm(x * 0.4, y * 0.6, 90) > 0.55 ? (y < high ? 0xd8e2ee : 0x3a4450) : y < high ? 0x2e3640 : 0x4a5562
        base[at] = hash(x * 3.1 + y * 7.9) > 0.97 ? mix(color, 0x8a7a5a, 0.6) : color
        kind[at] = bank
        continue
      }
      const edge = Math.min(y - high, low - 1 - y)
      base[at] = band(water, Math.min(1, edge / 6) * 0.7 + (fbm(x * 0.04, y * 0.1, 94) - 0.5) * 0.3, x, y, 0.8)
      const open = openAt(x, y)
      if (open > 0.08) {
        kind[at] = hole
        continue
      }
      if (open > -0.04) {
        kind[at] = rim
        ice[at] = 0xe6f2fa
        continue
      }
      const snowed = fbm(x * 0.08, y * 0.18, 95) + (edge < 3 ? 0.25 : 0)
      if (snowed > 0.6) {
        kind[at] = powder
        ice[at] = band(powderTones, (snowed - 0.6) * 2.2, x, y, 1)
        continue
      }
      const cracked = Math.abs(fbm(x * 0.07, y * 0.16, 96) - 0.5) < 0.018
      const bubble = hash(x * 5.1 + y * 9.7) > 0.988
      kind[at] = cracked || bubble ? crack : clear
      ice[at] = cracked ? 0xe2f0fa : bubble ? 0xd4eaf8 : band(clearTones, 0.3 + Math.min(edge, 6) * 0.05 + (fbm(x * 0.03, y * 0.08, 99) - 0.5) * 0.25, x, y, 0.5)
    }
  }
  const boughs = ([[-2, -2, 0.55, width * 0.2], [-2, height * 0.35, 0.15, width * 0.11], [width + 2, height + 2, Math.PI + 0.5, width * 0.18], [width + 2, height * 0.5, Math.PI - 0.1, width * 0.08]] as const).map(
    ([ox, oy, angle, length]): Bough => ({ ox, oy, angle, length, seed: ox + oy }),
  )
  return { width, height, ...shore, base, ice, kind, boughs }
}

function surface(canvas: Canvas, seconds: number, _mood: Mood, layout: FrozenLayout): void {
  const { width, height } = canvas
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const at = y * width + x
      const kind = layout.kind[at] ?? bank
      if (kind === hole) {
        const mist = fbm((x - seconds * 1.5) * 0.06, y * 0.15, 98)
        if (mist > 0.6) canvas.set(x, y, mix(canvas.get(x, y), 0xdde6ee, (mist - 0.6) * 0.8))
      } else if (kind === clear) canvas.set(x, y, mix(canvas.get(x, y), layout.ice[at] ?? 0, 0.55))
      else if (kind !== bank) canvas.set(x, y, layout.ice[at] ?? 0)
    }
  }
}

function drawBoughs(canvas: Canvas, boughs: readonly Bough[]): void {
  for (const pass of ["shadow", "bough"] as const) {
    for (const bough of boughs) {
      for (let step = 0; step <= bough.length; step += 0.5) {
        const x = bough.ox + Math.cos(bough.angle) * step
        const y = bough.oy + Math.sin(bough.angle) * step * 0.6
        const spread = (1 - step / bough.length) * 4 + 1
        for (let reach = -spread; reach <= spread; reach += 0.5) {
          const px = x - Math.sin(bough.angle) * reach + Math.abs(reach) * 0.6 * Math.cos(bough.angle)
          const py = y + Math.cos(bough.angle) * reach * 0.8
          if (hash(Math.floor(px) * 3.7 + Math.floor(py) * 1.3 + bough.seed) > 0.82) continue
          if (pass === "shadow") {
            canvas.set(px + 3, py + 4, mix(canvas.get(px + 3, py + 4), 0x1a2a48, 0.35))
            continue
          }
          const lit = -reach * Math.sign(Math.cos(bough.angle) || 1) * 0.3 + (fbm(px * 0.5, py * 0.5, bough.seed) - 0.5)
          const snowy = fbm(px * 0.4, py * 0.4, bough.seed + 5) > 0.55 && reach < 0
          canvas.set(px, py, band(snowy ? snowOnNeedles : needles, 0.5 + lit, px, py, 1))
        }
      }
    }
  }
}

function top(canvas: Canvas, seconds: number, _mood: Mood, layout: FrozenLayout): void {
  const { width, height } = canvas
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const kind = layout.kind[y * width + x]
      if (kind !== bank && kind !== powder) continue
      const sparkle = hash(x * 4.7 + y * 11.3)
      if (sparkle > 0.985 && Math.sin(seconds * 2.4 + sparkle * 700) > 0.7) canvas.set(x, y, 0xffffff)
    }
  }
  drawBoughs(canvas, layout.boughs)
}

export const frozen: Place<FrozenLayout> = {
  id: "frozen",
  name: "Frozen pond",
  fish: "koi",
  weather: "snow",
  pace: 0.6,
  plan,
  under: (canvas, _seconds, _mood, layout) => canvas.pixels.set(layout.base),
  offset: (_layout, _x, _y, deep) => [1 + deep * 2, 2 + deep * 2],
  shadow: (layout, x, y, color) => (layout.inWater(x, y) ? mix(color, 0x000000, 0.4) : color),
  sink: (_layout, _x, _y, deep) => [0x0a1a26, 0.08 + deep * 0.4],
  wet: (layout, x, y) => x >= 0 && x < layout.width && layout.kind[Math.floor(y) * layout.width + Math.floor(x)] === hole,
  surface,
  top,
}
