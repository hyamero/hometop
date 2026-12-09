import { mix } from "../../core/color.ts"
import { type Canvas, createCanvas } from "../canvas.ts"
import type { Mood } from "../mood.ts"
import { band, ellipse, fbm, hash, noise, pick } from "../paint.ts"
import type { Layout, Place } from "../pond.ts"
import { drawFern, drawFireflies, drawStone, type Frond, fernShadow, type Stone } from "../scenery.ts"

type Log = { x0: number; y0: number; x1: number; y1: number; radius: number }
type StreamLayout = Layout & {
  center(x: number): number
  half(x: number): number
  /** 1 midstream, 0 at the water's edge, below 0 on the gravel and the bank. */
  depthAt(x: number, y: number): number
  base: Uint32Array
  /** The water's colour over each pixel, and how much of it covers the bed. */
  tint: Uint32Array
  absorb: Float32Array
  boulders: Stone[]
  ferns: Frond[]
  log: Log
}

const bed = [0x4a4436, 0x5e5644, 0x746a54, 0x8a7e64] as const
const gravel = [0x5a5650, 0x74706a, 0x8e8a82, 0xa8a49a] as const
const bank = [0x101c0e, 0x182814, 0x22361a, 0x2e4622] as const
const pebbleTones: [number, ...number[]] = [0x8a877c, 0x6c675b, 0xa69c86, 0x7a8784, 0x9a7f68]
const rock = [0x2a2826, 0x46423c, 0x6a645a, 0x938a7c, 0xbcb2a0] as const
const fern = [0x2f6a2a, 0x4e9a3a, 0x7cc452] as const
const foam = 0xf4fbfa
const current = 4

function plan(width: number, height: number): StreamLayout {
  const center = (x: number) => height * 0.5 + Math.sin(x * 0.035 + 1) * height * 0.08
  const half = (x: number) => height * 0.3 + Math.sin(x * 0.05) * Math.min(2, height * 0.1)
  const depthAt = (x: number, y: number) => 1 - Math.abs(y - center(x)) / half(x)
  const floor = createCanvas(width, height)
  const base = floor.pixels
  const tint = new Uint32Array(width * height)
  const absorb = new Float32Array(width * height)
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const at = y * width + x
      const deep = depthAt(x, y)
      if (deep > 0) {
        base[at] = band(bed, fbm(x * 0.3, y * 0.6, 101) * 0.7 + hash(x * 1.7 + y * 3.1) * 0.3, x, y, 0.9)
        tint[at] = mix(0x2a7a78, 0x0a2a36, Math.min(1, deep * 1.3))
        absorb[at] = 0.2 + Math.min(1, deep * 1.2) * 0.65
      } else if (deep > -0.18) base[at] = band(gravel, fbm(x * 0.5, y * 0.8, 102) * 0.6 + hash(x * 2.3 + y * 1.1) * 0.4 + (deep > -0.05 ? -0.3 : 0), x, y, 1)
      else base[at] = band(bank, fbm(x * 0.22, y * 0.45, 103), x, y, 1)
    }
  }
  for (let index = 0; index < (width * height) / 40; index++) {
    const x = hash(index + 1.3) * width
    const y = hash(index + 2.9) * height
    const deep = depthAt(x, y)
    if (deep < -0.15 || hash(index + 4.1) < deep * 1.4) continue
    const color = pick(pebbleTones, index)
    ellipse(floor, x, y, 0.8 + hash(index + 5.5) * 1.2, 0.6 + hash(index + 6.7) * 0.7, (_x, _y, _color, nx, ny) => {
      const lit = -nx * 0.6 - ny * 0.8
      return lit > 0.35 ? mix(color, 0xffffff, 0.25) : lit < -0.35 ? mix(color, 0x000000, 0.3) : color
    })
  }
  const boulders = [0.42, 0.72].map((share, index): Stone => ({ x: width * share, y: center(width * share) + (index ? -2 : 3), rx: 4 + index, ry: 2.8 + index * 0.4, seed: 110 + index }))
  const ferns = Array.from({ length: Math.round(width / 10) }, (_, index): Frond => {
    const x = hash(index + 300) * width
    const onTop = hash(index + 330) > 0.5
    const y = onTop ? center(x) - half(x) - 3 : center(x) + half(x) + 3
    return { x, y, angle: (onTop ? Math.PI / 2 : -Math.PI / 2) + (hash(index + 360) - 0.5) * 1.2, length: 5 + hash(index + 390) * 5, seed: index }
  })
  const log = { x0: width * 0.04, y0: -3, x1: width * 0.2, y1: center(width * 0.2) - 1, radius: 1.8 }
  const lane = center(width / 2)
  const box = { x: 0, y: lane - half(width / 2) * 0.55, width, height: half(width / 2) * 1.1 }
  return { width, height, center, half, depthAt, base, tint, absorb, boulders, ferns, log, box, flow: current }
}

function veil(canvas: Canvas, _seconds: number, _mood: Mood, layout: StreamLayout): void {
  for (let at = 0; at < canvas.pixels.length; at++) {
    const absorb = layout.absorb[at] ?? 0
    if (absorb > 0) canvas.pixels[at] = mix((canvas.pixels[at] ?? 0) & 0xffffff, layout.tint[at] ?? 0, absorb)
  }
}

function surface(canvas: Canvas, seconds: number, _mood: Mood, layout: StreamLayout): void {
  const { width, height } = canvas
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const deep = layout.depthAt(x, y)
      if (deep <= 0) continue
      const streak = noise((x - seconds * (5 + deep * 7)) * 0.09, y * 0.9, 104)
      if (streak > 0.78) canvas.set(x, y, mix(canvas.get(x, y), 0xb8e4e8, (streak - 0.78) * 2.2))
      if (deep < 0.12 && Math.sin(seconds * 3 + x * 0.6 + y) > 0.6) canvas.set(x, y, mix(canvas.get(x, y), 0xe8f6f4, 0.45))
    }
  }
  for (let index = 0; index < Math.round(width / 9); index++) {
    const lane = (hash(index + 500) - 0.5) * 1.4
    const travel = ((hash(index + 510) * (width + 20) + seconds * (6 + hash(index + 520) * 5)) % (width + 20)) - 10
    const y = layout.center(travel) + lane * layout.half(travel) * 0.7
    if (hash(index + 530) > 0.6) {
      canvas.set(travel, y, index % 2 ? 0xd8902a : 0xb8501e)
      canvas.set(travel + 1, y, index % 2 ? 0xa86a1a : 0x8a3a16)
    } else canvas.set(travel, y, mix(canvas.get(travel, y), 0xffffff, 0.7))
  }
  for (const stone of layout.boulders) {
    for (let bubble = 0; bubble < 40; bubble++) {
      const age = (seconds * 0.9 + hash(bubble + stone.seed)) % 1
      const side = bubble % 2 ? 1 : -1
      const along = age * 16
      const x = stone.x + stone.rx * 0.6 + along
      const y = stone.y + side * (stone.ry * 0.7 + along * 0.32) + (hash(bubble * 3.3) - 0.5) * 1.2
      if (layout.depthAt(x, y) > 0) canvas.set(x, y, mix(canvas.get(x, y), foam, 0.7 * (1 - age)))
    }
    for (let step = 0; step < 14; step++) {
      const angle = Math.PI * 0.55 + (step / 13) * Math.PI * 0.9
      const x = stone.x + Math.cos(angle) * (stone.rx + 0.8)
      const y = stone.y + Math.sin(angle) * (stone.ry + 0.8)
      canvas.set(x, y, mix(canvas.get(x, y), foam, 0.55 + Math.sin(seconds * 6 + step) * 0.2))
    }
  }
}

function drawLog(canvas: Canvas, { x0, y0, x1, y1, radius }: Log): void {
  const length = Math.hypot(x1 - x0, y1 - y0)
  const ax = (x1 - x0) / length
  const ay = (y1 - y0) / length
  for (const pass of ["shadow", "log"] as const) {
    for (let step = 0; step <= length; step += 0.5) {
      for (let reach = -radius; reach <= radius; reach += 0.5) {
        const x = x0 + ax * step - ay * reach
        const y = y0 + ay * step + ax * reach
        if (pass === "shadow") {
          canvas.set(x + 2, y + 2.5, mix(canvas.get(x + 2, y + 2.5), 0x020604, 0.45))
          continue
        }
        const lit = -reach / radius
        let color = Math.round(reach * 2) % 2 ? 0x5a3e26 : 0x6e4c2e
        if (lit > 0.4) color = mix(color, 0xc8a070, 0.3)
        if (lit < -0.5) color = mix(color, 0x000000, 0.35)
        if (fbm(x * 0.4, y * 0.4, 120) > 0.6 && lit > -0.2) color = hash(x + y) > 0.5 ? 0x4e7a2e : 0x3a6224
        if (step > length - 0.8) color = Math.abs(reach) < 0.6 ? 0x8a6a42 : 0xc8a878
        canvas.set(x, y, color)
      }
    }
  }
  for (const [share, side] of [[0.3, -1], [0.55, -1], [0.62, 1]] as const) {
    const x = x0 + ax * length * share - ay * side * (radius + 0.5)
    const y = y0 + ay * length * share + ax * side * (radius + 0.5)
    canvas.set(x, y, 0xe8783a)
    canvas.set(x + 1, y, 0xf09a52)
    canvas.set(x, y + 1, 0xf6e2c4)
  }
}

function top(canvas: Canvas, seconds: number, mood: Mood, layout: StreamLayout): void {
  const wet = (x: number, y: number) => layout.depthAt(x, y) > 0
  for (const stone of layout.boulders) drawStone(canvas, stone, rock, { moss: [0x3b6a2a, 0x5a8f38], shadow: (_x, _y, color) => mix(color, 0x020808, 0.45) })
  drawLog(canvas, layout.log)
  for (const frond of layout.ferns) drawFern(canvas, frond, seconds, fern, fernShadow(canvas, wet, 0.4))
  for (const frond of layout.ferns) drawFern(canvas, frond, seconds, fern)
  drawFireflies(canvas, seconds, mood)
}

export const stream: Place<StreamLayout> = {
  id: "stream",
  name: "Mountain stream",
  fish: "koi",
  plan,
  under: (canvas, _seconds, _mood, layout) => canvas.pixels.set(layout.base),
  offset: (layout, x, y) => {
    const deep = Math.max(0, layout.depthAt(x, y))
    return [1 + deep * 3, 1 + deep * 2.5]
  },
  shadow: (layout, x, y, color) => (layout.depthAt(x, y) > 0 ? mix(color, 0x0a1410, 0.45) : color),
  sink: (layout, x, y, deep) => [0x0a2a30, 0.04 + Math.max(0, layout.depthAt(x, y)) * 0.18 + deep * 0.25],
  wet: (layout, x, y) => layout.depthAt(x, y) > 0,
  veil,
  surface,
  top,
}
