import { mix } from "../../core/color.ts"
import type { Canvas } from "../canvas.ts"
import type { Mood } from "../mood.ts"
import { band, clamp01, fbm, hash, pick } from "../paint.ts"
import type { Layout, Place } from "../pond.ts"
import { drawFireflies, type Shore, shoreline } from "../scenery.ts"
import type { Point } from "../swimmers.ts"

type Leaf = { x: number; y: number; color: number; big: boolean; turn: number; sunk: boolean }
type MapleLayout = Layout & Shore & {
  deck: { left: number; width: number }
  /** How high the bridge's arch rises over a row, 0 at the banks to 1 midstream. */
  arch(y: number): number
  base: Uint32Array
  /** Canopy pixels, drawn over everything, each marked so that even a black one counts as a leaf. */
  leafAt: Uint32Array
  shade: Uint8Array
  floating: Leaf[]
}

const water = [0x050f0f, 0x081716, 0x0c201e, 0x112a27, 0x173430] as const
const ground = [0x1c170e, 0x282012, 0x352a17, 0x43361d] as const
const moss = [0x2f3d18, 0x435622] as const
const litter: [number, ...number[]] = [0xb8321e, 0xe0602a, 0xd89a2a, 0x8e2216]
const leafMark = 0x1000000
const canopyShade = 1
const bridgeShade = 2

type Canopy = { cx: number; cy: number; radius: number; tones: readonly [number, ...number[]]; seed: number }

function plan(width: number, height: number): MapleLayout {
  const shore = shoreline(width, height, 61, { top: [1.5, 4], bottom: [1.5, 3.5], corner: 6 })
  const deck = { left: Math.round(width * 0.3) - 4, width: 9 }
  const arch = (y: number) => Math.sin(Math.PI * clamp01((y + 0.5) / height))
  const base = new Uint32Array(width * height)
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const [high, low] = shore.shoreAt(x)
      let color: number
      if (y >= high && y < low) {
        const edge = Math.min(y - high, low - 1 - y)
        color = band(water, Math.min(1, edge / 6) * 0.75 + (fbm(x * 0.04, y * 0.1, 63) - 0.5) * 0.35, x, y, 0.8)
      } else if (y >= high - 1 && y < low + 1) color = 0x120e08
      else {
        color = band(ground, fbm(x * 0.22, y * 0.4, 64), x, y, 1)
        if (fbm(x * 0.1, y * 0.2, 65) > 0.6) color = moss[hash(x * 1.3 + y * 2.9) > 0.5 ? 1 : 0]
        if (hash(x * 7.3 + y * 1.9) > 0.9) color = pick(litter, hash(x * 2.1 + y * 5.3) * litter.length)
      }
      base[y * width + x] = color
    }
  }
  const canopies: Canopy[] = [
    { cx: width - 4, cy: -2, radius: Math.min(20, height * 0.5), tones: [0x4a100c, 0x7e1c12, 0xb0301c, 0xd85428, 0xf28a44], seed: 3 },
    { cx: 6, cy: height + 1, radius: Math.min(13, height * 0.34), tones: [0x5a3a0e, 0x966012, 0xc8901e, 0xeabc36, 0xf8de6a], seed: 8 },
  ]
  const leafAt = new Uint32Array(width * height)
  const shade = new Uint8Array(width * height)
  for (const tree of canopies) {
    for (let y = 0; y < height; y++) {
      for (let x = 0; x < width; x++) {
        const reach = Math.hypot(x - tree.cx, (y - tree.cy) * 1.25) / tree.radius
        if (reach > 0.7 + 0.45 * fbm(x * 0.18, y * 0.3, tree.seed)) continue
        if (reach > 0.6 && fbm(x * 0.5, y * 0.8, tree.seed + 2) > 0.66) continue
        const light = -(x - tree.cx + (y - tree.cy)) / tree.radius
        leafAt[y * width + x] = band(tree.tones, 0.45 + light * 0.3 + (fbm(x * 0.35, y * 0.6, tree.seed + 1) - 0.5) * 0.8, x, y, 1) | leafMark
        if (x + 4 < width && y + 5 < height) shade[(y + 5) * width + x + 4] = canopyShade
      }
    }
  }
  for (let y = 0; y + 2 < height; y++) {
    const off = Math.round(2 + arch(y) * 4)
    for (let column = 0; column < deck.width; column++) {
      const sx = deck.left + column + off
      if (sx >= 0 && sx < width) shade[(y + 2) * width + sx] = bridgeShade
    }
  }
  const floating: Leaf[] = []
  for (let index = 0; floating.length < Math.round((width * height) / 420) && index < 600; index++) {
    const x = hash(index + 700) * width
    const y = hash(index + 710) * height
    if (!shore.inWater(x, y) || (x > deck.left - 2 && x < deck.left + deck.width + 2)) continue
    floating.push({ x, y, color: pick(litter, index), big: hash(index + 720) > 0.6, turn: index, sunk: hash(index + 730) > 0.72 })
  }
  return { width, height, ...shore, deck, arch, base, leafAt, shade, floating }
}

type LeafPaint = (below: number, tone: number) => number
const solid: LeafPaint = (_below, tone) => tone
const sunken: LeafPaint = (below, tone) => mix(below, tone, 0.3)
const shadowed = (strength: number): LeafPaint => (below) => mix(below, 0x000000, strength)

function mapleLeaf(canvas: Canvas, x: number, y: number, big: boolean, turn: number, color: number, paint: LeafPaint): void {
  const light = mix(color, 0xffffff, 0.2)
  const dark = mix(color, 0x000000, 0.25)
  const cells: [number, number, number][] = [[0, -1, light], [-1, 0, light], [0, 0, mix(color, 0x000000, 0.12)], [1, 0, dark], [0, 1, dark], [1, 2, 0x5a2a14]]
  if (big) cells.push([0, -2, light], [-2, -1, light], [2, -1, color], [-1, 1, color], [1, 1, dark])
  for (const [dx, dy, tone] of cells) {
    let rx = dx
    let ry = dy
    for (let quarter = 0; quarter < turn; quarter++) [rx, ry] = [-ry, rx]
    canvas.set(x + rx, y + ry, paint(canvas.get(x + rx, y + ry), tone))
  }
}

const fallSeconds = 6
const falling = 3
const splash = 0.22

function fallingSpot(layout: MapleLayout, cycle: number, index: number): Point {
  return [8 + hash(cycle * 7.7 + index * 3.1) * (layout.width - 16), 6 + hash(cycle * 5.3 + index * 1.7) * (layout.height - 12)]
}

function under(canvas: Canvas, seconds: number, _mood: Mood, layout: MapleLayout): void {
  const { width, height } = canvas
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      let color = layout.base[y * width + x] ?? 0
      const twinkle = hash(x * 7.13 + y * 13.7)
      if (twinkle > 0.994 && layout.inWater(x, y) && Math.sin(seconds * 1.6 + twinkle * 900) > 0.55) color = mix(color, 0x8fc8c0, 0.35)
      canvas.set(x, y, color)
    }
  }
  for (const leaf of layout.floating) {
    if (leaf.sunk) mapleLeaf(canvas, leaf.x + 0.5, leaf.y, leaf.big, leaf.turn % 4, leaf.color, sunken)
  }
}

function surface(canvas: Canvas, seconds: number, _mood: Mood, layout: MapleLayout): void {
  layout.floating.forEach((leaf, index) => {
    if (leaf.sunk) return
    const x = leaf.x + Math.sin(seconds * 0.07 + index) * 3
    const y = leaf.y + Math.cos(seconds * 0.05 + index * 1.3) * 1.2
    const turn = Math.floor(seconds * 0.08 + index * 0.37) % 4
    mapleLeaf(canvas, x + 1, y + 1, leaf.big, turn, leaf.color, shadowed(0.4))
    mapleLeaf(canvas, x, y, leaf.big, turn, leaf.color, solid)
  })
  for (let index = 0; index < falling; index++) {
    const clock = seconds / fallSeconds + index / falling
    const age = clock % 1
    if (age > splash) continue
    const [lx, ly] = fallingSpot(layout, Math.floor(clock) - 1, index)
    if (!layout.inWater(lx, ly)) continue
    const radius = 0.8 + (age / splash) * 4
    for (let step = 0; step < 24; step++) {
      const angle = (step / 24) * Math.PI * 2
      const px = lx + Math.cos(angle) * radius
      const py = ly + Math.sin(angle) * radius * 0.75
      if (layout.inWater(px, py)) canvas.set(px, py, mix(canvas.get(px, py), 0xbfe0da, 0.4 * (1 - age / splash)))
    }
  }
}

function drawBridge(canvas: Canvas, layout: MapleLayout): void {
  const { deck, arch, height } = layout
  for (let y = 0; y < height; y++) {
    const slope = Math.cos(Math.PI * clamp01((y + 0.5) / height))
    const lift = arch(y)
    for (let column = 0; column < deck.width; column++) {
      let color: number
      if (column === 0) color = mix(0xd8483a, 0xff8a6a, lift * 0.2)
      else if (column === deck.width - 1) color = mix(0xa82c22, 0x5a140e, 0.2 - lift * 0.2)
      else {
        const plank = y % 3 === 2 ? 0x5e3c22 : hash(Math.floor(y / 3) * 3.1) > 0.5 ? 0x9a6a40 : 0x8a5c36
        color = mix(plank, slope > 0 ? 0xffe2b4 : 0x000000, Math.abs(slope) * 0.2)
      }
      canvas.set(deck.left + column, y, color)
    }
    if (y % 6 === 3) {
      canvas.set(deck.left - 1, y, 0x6a1a12)
      canvas.set(deck.left + deck.width, y, 0x4a120c)
      canvas.set(deck.left, y, 0xf0c860)
    }
    if (!layout.inWater(deck.left + 4, y)) {
      canvas.set(deck.left - 2, y, mix(0x6a6a64, 0x000000, slope < 0 ? 0.2 : 0))
      canvas.set(deck.left + deck.width + 1, y, 0x4a4a46)
    }
  }
}

function top(canvas: Canvas, seconds: number, mood: Mood, layout: MapleLayout): void {
  const { width, height } = canvas
  for (let at = 0; at < width * height; at++) {
    const shade = layout.shade[at] ?? 0
    if (shade) canvas.pixels[at] = mix((canvas.pixels[at] ?? 0) & 0xffffff, 0x000000, shade === bridgeShade ? 0.6 : 0.42)
  }
  drawBridge(canvas, layout)
  for (let at = 0; at < width * height; at++) {
    const leaf = layout.leafAt[at] ?? 0
    if (!leaf) continue
    const x = at % width
    const y = Math.floor(at / width)
    const twinkle = hash(x * 3.3 + y * 8.1)
    canvas.set(x, y, twinkle > 0.96 && Math.sin(seconds * 2 + twinkle * 60) > 0.5 ? mix(leaf, 0xffd090, 0.35) : leaf)
  }
  for (let index = 0; index < falling; index++) {
    const clock = seconds / fallSeconds + index / falling
    const fall = 1 - (clock % 1)
    if (fall < 0.06) continue
    const [lx, ly] = fallingSpot(layout, Math.floor(clock), index)
    const x = lx - fall * 10 + Math.sin(fall * 12 + index) * 2
    const y = ly - fall * 6
    const color = pick(litter, Math.floor(clock) + index)
    const turn = Math.floor(fall * 24) % 4
    mapleLeaf(canvas, x + fall * 6, y + fall * 8, false, turn, color, shadowed(0.35))
    mapleLeaf(canvas, x, y, false, turn, Math.floor(fall * 40) % 2 ? color : mix(color, 0x000000, 0.25), solid)
  }
  drawFireflies(canvas, seconds, mood)
}

export const maple: Place<MapleLayout> = {
  id: "maple",
  name: "Maple bridge",
  fish: "ducks",
  plan,
  under,
  offset: (_layout, _x, _y, deep) => [1.5 + deep * 2.5, 2 + deep * 2.5],
  shadow: (layout, x, y, color) => (layout.inWater(x, y) ? mix(color, 0x010404, 0.5) : color),
  sink: (_layout, _x, _y, deep) => [0x0a1c1c, 0.05 + deep * 0.45],
  wet: (layout, x, y) => layout.inWater(x, y),
  surface,
  top,
}
