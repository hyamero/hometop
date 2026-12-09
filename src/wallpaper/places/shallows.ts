import { mix } from "../../core/color.ts"
import { type Canvas, createCanvas } from "../canvas.ts"
import type { Mood } from "../mood.ts"
import { band, disc, ellipse, fbm, hash, pick } from "../paint.ts"
import type { Layout, Place } from "../pond.ts"
import { drawFireflies, drawPad, type Pad } from "../scenery.ts"

type ShallowsLayout = Layout & {
  /** Water depth per pixel: below 0 is dry sand, 1 is the deep corner. */
  depth: Float32Array
  depthAt(x: number, y: number): number
  /** The sand and pebbles under the water. */
  floor: Uint32Array
  /** The water's colour over each wet pixel, and how much of it covers the floor; dry pixels hold the beach. */
  water: Uint32Array
  cover: Float64Array
  beach: Uint32Array
  weeds: { x: number; y: number; seed: number; blades: number }[]
  pads: Pad[]
  tufts: { x: number; y: number; seed: number }[]
}

const pebbleTones: [number, ...number[]] = [0x8a877c, 0x6c675b, 0xa69c86, 0x7a8784, 0x9a7f68]
const sand = [0x8f7a52, 0xa68f63, 0xbca476, 0xd2bb8a] as const
const dry = [0xb9a77c, 0xd0be90, 0xe2d2a6] as const
const grass = [0x2d5a24, 0x4a8a34, 0x78b84a] as const
const padTones = [0x1f5a26, 0x2f7a30, 0x4aa443, 0x86d465] as const

function plan(width: number, height: number): ShallowsLayout {
  const depth = new Float32Array(width * height)
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) depth[y * width + x] = (x / width) * 0.85 + (1 - y / height) * 0.75 - 0.42 + (fbm(x * 0.045, y * 0.1, 31) - 0.5) * 0.45
  }
  const depthAt = (x: number, y: number) => depth[Math.max(0, Math.min(height - 1, Math.round(y))) * width + Math.max(0, Math.min(width - 1, Math.round(x)))] ?? 0
  const floor = createCanvas(width, height)
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) floor.set(x, y, band(sand, fbm(x * 0.3, y * 0.6, 17) * 0.7 + hash(x * 1.7 + y * 3.1) * 0.3, x, y, 0.9))
  }
  for (let index = 0, pebbles = 0; pebbles < (width * height) / 55 && index < 4000; index++) {
    const x = hash(index + 1.3) * width
    const y = hash(index + 2.9) * height
    if (hash(index + 4.1) < depthAt(x, y) * 1.1) continue
    pebbles++
    const color = pick(pebbleTones, index)
    ellipse(floor, x, y, 0.8 + hash(index + 5.5) * 1.3, 0.6 + hash(index + 6.7) * 0.8, (_x, _y, _color, nx, ny) => {
      const lit = -nx * 0.6 - ny * 0.8
      return lit > 0.35 ? mix(color, 0xffffff, 0.25) : lit < -0.35 ? mix(color, 0x000000, 0.3) : color
    })
  }
  const water = new Uint32Array(width * height)
  const cover = new Float64Array(width * height)
  const beach = new Uint32Array(width * height)
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const at = y * width + x
      const deep = depth[at] ?? 0
      if (deep >= 0) {
        water[at] = mix(0x3fa89a, 0x0a2f45, Math.min(1, deep * 1.1))
        cover[at] = 0.12 + Math.min(1, deep) * 0.85
        continue
      }
      const dune = band(dry, fbm(x * 0.4, y * 0.7, 51), x, y, 0.8)
      beach[at] = deep > -0.07 ? mix(dune, 0x6f6248, 0.45) : dune
    }
  }
  const weeds: ShallowsLayout["weeds"] = []
  for (let index = 0; weeds.length < Math.round(width / 16) && index < 400; index++) {
    const x = hash(index + 71) * width
    const y = hash(index + 73) * height
    const deep = depthAt(x, y)
    if (deep >= 0.25 && deep <= 0.75) weeds.push({ x, y, seed: index, blades: 3 + Math.floor(hash(index + 75) * 3) })
  }
  const pads: Pad[] = []
  for (let index = 0; pads.length < Math.max(3, Math.round(width / 30)) && index < 400; index++) {
    const x = hash(index + 91) * width
    const y = hash(index + 93) * height
    if (depthAt(x, y) < 0.3 || pads.some((pad) => Math.hypot(pad.x - x, pad.y - y) < 12)) continue
    pads.push({ x, y, radius: 2.4 + hash(index + 95) * 2.6, notch: hash(index + 97) * Math.PI * 2 })
  }
  const tufts: ShallowsLayout["tufts"] = []
  for (let index = 0; index < 400 && tufts.length < Math.round(width / 12); index++) {
    const x = hash(index + 111) * width
    const y = hash(index + 113) * height
    if (depthAt(x, y) <= -0.08) tufts.push({ x, y, seed: index })
  }
  return { width, height, depth, depthAt, floor: floor.pixels, water, cover, beach, weeds, pads, tufts, box: { x: width * 0.3, y: 0, width: width * 0.7, height: height * 0.85 } }
}

function under(canvas: Canvas, seconds: number, _mood: Mood, layout: ShallowsLayout): void {
  const { width, height } = canvas
  canvas.pixels.set(layout.floor)
  for (const weed of layout.weeds) {
    for (let blade = 0; blade < weed.blades; blade++) {
      const length = 6 + hash(weed.seed * 7 + blade) * 7
      const lean = hash(weed.seed * 3 + blade) * 1.2 - 0.6
      for (let step = 0; step <= length; step += 0.5) {
        const sway = Math.sin(seconds * 0.8 - step * 0.35 + weed.seed + blade) * (step / length) * 1.6
        canvas.set(weed.x + lean * step * 0.4 + sway + blade * 0.8, weed.y - step * 0.5, mix(0x2e6a34, 0x5fa64a, step / length))
      }
    }
  }
  const time = seconds * 0.9
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const deep = layout.depth[y * width + x] ?? -1
      if (deep < 0) continue
      const caustic = Math.abs(Math.sin(x * 0.33 + time + Math.sin(y * 0.29 + time * 0.6) * 1.7) + Math.sin(y * 0.47 - time * 0.7 + Math.sin(x * 0.19 - time * 0.4) * 1.4))
      if (caustic < 0.3) canvas.set(x, y, mix(canvas.get(x, y), 0xfff6d6, 0.6 * (1 - Math.min(1, deep))))
    }
  }
  for (const pad of layout.pads) {
    const deep = Math.max(0, layout.depthAt(pad.x, pad.y))
    disc(canvas, pad.x + 1 + deep * 6, pad.y + 1 + deep * 4, pad.radius, (_x, _y, color) => mix(color, 0x0a1410, 0.5))
  }
}

function veil(canvas: Canvas, _seconds: number, _mood: Mood, layout: ShallowsLayout): void {
  for (let at = 0; at < canvas.pixels.length; at++) {
    const cover = layout.cover[at] ?? 0
    if (cover > 0) canvas.pixels[at] = mix((canvas.pixels[at] ?? 0) & 0xffffff, layout.water[at] ?? 0, cover)
  }
}

function surface(canvas: Canvas, seconds: number, _mood: Mood, layout: ShallowsLayout): void {
  for (const pad of layout.pads) drawPad(canvas, { ...pad, x: pad.x + Math.sin(seconds * 0.1 + pad.notch) * 0.5 }, padTones, null)
  for (let index = 0; index < (canvas.width * canvas.height) / 160; index++) {
    const x = hash(index + 801) * canvas.width
    const y = hash(index + 803) * canvas.height
    if (layout.depthAt(x, y) < 0.05) continue
    const shine = Math.sin(seconds * 2.2 + hash(index + 805) * 40)
    if (shine > 0.82) canvas.set(x, y, mix(canvas.get(x, y), 0xffffff, 0.75))
    else if (shine > 0.6) canvas.set(x, y, mix(canvas.get(x, y), 0xffffff, 0.3))
  }
}

function top(canvas: Canvas, seconds: number, mood: Mood, layout: ShallowsLayout): void {
  for (let y = 0; y < canvas.height; y++) {
    for (let x = 0; x < canvas.width; x++) {
      const at = y * canvas.width + x
      const beach = layout.beach[at] ?? 0
      if (beach) canvas.set(x, y, beach)
      else if ((layout.depth[at] ?? 1) < 0.04 && Math.sin(seconds * 1.4 + x * 0.2 + y * 0.3) > 0.2) canvas.set(x, y, mix(canvas.get(x, y), 0xf2fbf6, 0.55))
    }
  }
  for (const tuft of layout.tufts) {
    for (let blade = 0; blade < 5; blade++) {
      const angle = -Math.PI / 2 + (blade - 2) * 0.45 + Math.sin(seconds * 1.2 + tuft.seed) * 0.08
      for (let step = 0; step <= 3.5; step += 0.5) canvas.set(tuft.x + Math.cos(angle) * step, tuft.y + Math.sin(angle) * step * 0.8, grass[Math.min(2, Math.floor(step / 1.3))] ?? grass[2])
    }
  }
  drawFireflies(canvas, seconds, mood)
}

export const shallows: Place<ShallowsLayout> = {
  id: "shallows",
  name: "Clear shallows",
  fish: "mixed",
  plan,
  under,
  offset: (layout, x, y) => {
    const deep = Math.max(0, layout.depthAt(x, y))
    return [1 + deep * 7, 1 + deep * 5]
  },
  shadow: (_layout, _x, _y, color) => mix(color, 0x0a1410, 0.5),
  sink: (layout, x, y, deep) => [0x0a2f45, Math.min(0.2, Math.max(0, layout.depthAt(x, y)) * 0.2) + deep * 0.15],
  wet: (layout, x, y) => layout.depthAt(x, y) >= 0,
  veil,
  surface,
  top,
}
