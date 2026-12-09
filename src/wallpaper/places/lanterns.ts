import { mix } from "../../core/color.ts"
import type { Canvas } from "../canvas.ts"
import { darkness, type Mood } from "../mood.ts"
import { band, fbm, glow, hash } from "../paint.ts"
import type { Layout, Place } from "../pond.ts"
import { drawFireflies, drawStone, type Shore, type Stone, shoreline } from "../scenery.ts"
import type { Point } from "../swimmers.ts"

type Floater = { reach: number; start: number; speed: number; red: boolean }
type Iris = { x: number; y: number; up: boolean; seed: number; bloom: boolean }
type LanternLayout = Layout & Shore & {
  base: Uint32Array
  stones: Stone[]
  lantern: { x: number; y: number }
  irises: Iris[]
  floaters: Floater[]
  eddy: { x: number; y: number; rx: number; ry: number }
}

const water = [0x040a10, 0x07121c, 0x0b1a26, 0x102430, 0x162e3a] as const
const ground = [0x10160e, 0x172012, 0x1f2c18, 0x2a3a1e] as const
const granite = [0x23272c, 0x3c4248, 0x5c636a, 0x808890, 0xa4abb2] as const
const dusk = 0.75

function plan(width: number, height: number): LanternLayout {
  const shore = shoreline(width, height, 81, { top: [2, 4], bottom: [2, 4], corner: 8 })
  const base = new Uint32Array(width * height)
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const [high, low] = shore.shoreAt(x)
      if (y >= high && y < low) {
        const edge = Math.min(y - high, low - 1 - y)
        base[y * width + x] = band(water, Math.min(1, edge / 6) * 0.8 + (fbm(x * 0.03, y * 0.09, 83) - 0.5) * 0.3, x, y, 0.8)
        continue
      }
      const color = band(ground, fbm(x * 0.25, y * 0.5, 84), x, y, 1)
      base[y * width + x] = hash(x * 5.3 + y * 2.7) > 0.93 ? mix(color, 0x5a5a50, 0.6) : color
    }
  }
  const stones = Array.from({ length: 6 }, (_, index): Stone => {
    const along = (index + 0.5) / 6
    const x = width * (0.07 + 0.25 * along) + Math.sin(along * 5) * 3
    const [high, low] = shore.shoreAt(x)
    return { x, y: low - 1 - along * (low - high - 2), rx: 3 + hash(index + 1) * 1.2, ry: 1.9 + hash(index + 2) * 0.7, seed: index + 20 }
  })
  const lantern = { x: Math.round(width * 0.24), y: Math.round(shore.shoreAt(width * 0.24)[0] + 1) }
  const irises: Iris[] = []
  for (let index = 0; index < Math.round(width / 11); index++) {
    const x = hash(index + 900) * width
    const [high, low] = shore.shoreAt(x)
    const onTop = hash(index + 910) > 0.5
    if (Math.abs(x - lantern.x) >= 6) irises.push({ x, y: onTop ? high - 1 : low, up: !onTop, seed: index, bloom: hash(index + 920) > 0.35 })
  }
  const floaters = Array.from({ length: width * height > 3000 ? 7 : 4 }, (_, index): Floater => ({
    reach: 0.35 + hash(index + 950) * 0.65,
    start: hash(index + 960) * Math.PI * 2,
    speed: 0.025 + hash(index + 970) * 0.02,
    red: hash(index + 980) > 0.6,
  }))
  const eddy = { x: width * 0.66, y: shore.box.y + shore.box.height / 2, rx: width * 0.24, ry: shore.box.height * 0.36 }
  return { width, height, ...shore, base, stones, lantern, irises, floaters, eddy }
}

function floatAt(layout: LanternLayout, seconds: number, floater: Floater): Point {
  const angle = floater.start + seconds * floater.speed
  const { eddy } = layout
  return [eddy.x + Math.cos(angle) * eddy.rx * floater.reach, eddy.y + Math.sin(angle) * eddy.ry * floater.reach + Math.sin(seconds * 0.7 + floater.start) * 0.4]
}

function under(canvas: Canvas, seconds: number, mood: Mood, layout: LanternLayout): void {
  const { width, height } = canvas
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      let color = layout.base[y * width + x] ?? 0
      const twinkle = hash(x * 7.13 + y * 13.7)
      if (mood.daylight > 0.5 && twinkle > 0.993 && layout.inWater(x, y) && Math.sin(seconds * 1.6 + twinkle * 900) > 0.55) color = mix(color, 0xa8d8e8, 0.35)
      canvas.set(x, y, color)
    }
  }
}

function surface(canvas: Canvas, seconds: number, mood: Mood, layout: LanternLayout): void {
  const night = darkness(mood, dusk)
  for (const floater of layout.floaters) {
    const [x, y] = floatAt(layout, seconds, floater)
    for (const [dx, dy] of [[1, 1], [2, 1], [1, 2], [2, 2], [0, 2], [2, 0]] as const) canvas.set(x + dx, y + dy, mix(canvas.get(x + dx, y + dy), 0x000000, 0.4 * (1 - night)))
    const paper = floater.red ? 0xd8503c : 0xf2e6c8
    const shade = floater.red ? 0xa83828 : 0xd2c2a0
    for (let dy = -1; dy <= 1; dy++) {
      for (let dx = -1; dx <= 1; dx++) {
        const corner = dx !== 0 && dy !== 0
        const tone = corner ? 0x4a3020 : dx + dy > 0 ? shade : paper
        if (night > 0.2 && !corner) canvas.light(x + dx, y + dy, mix(mix(tone, 0x1a1420, 0.5), floater.red ? 0xff8a5a : 0xffd890, night))
        else canvas.set(x + dx, y + dy, tone)
      }
    }
    if (night > 0.2) canvas.light(x, y, mix(0xc8b890, 0xfff4c8, night))
    else canvas.set(x, y, 0xfaf4e2)
  }
}

function drawStoneLantern(canvas: Canvas, x: number, y: number): void {
  for (let dy = -4; dy <= 4; dy++) {
    for (let dx = -4; dx <= 4; dx++) canvas.set(x + dx + 5, y + dy + 6, mix(canvas.get(x + dx + 5, y + dy + 6), 0x000000, 0.45))
  }
  for (let dy = -4; dy <= 4; dy++) {
    for (let dx = -4; dx <= 4; dx++) {
      const face = Math.abs(dx) > Math.abs(dy) ? (dx < 0 ? 0.25 : -0.3) : dy < 0 ? 0.35 : -0.2
      const edge = Math.max(Math.abs(dx), Math.abs(dy)) === 4
      const ridge = Math.abs(dx) === Math.abs(dy)
      let color = mix(0x6c7076, face > 0 ? 0xc8ccd0 : 0x1a1c20, Math.abs(face))
      if (ridge) color = mix(color, 0xd0d4d8, 0.25)
      if (edge) color = mix(color, 0x202428, 0.35)
      canvas.set(x + dx, y + dy, color)
    }
  }
  canvas.set(x, y, 0xb8bcc0)
  canvas.set(x - 1, y - 1, 0xe0e4e8)
}

function drawIris(canvas: Canvas, iris: Iris, seconds: number): void {
  for (let blade = 0; blade < 4; blade++) {
    const angle = (iris.up ? -Math.PI / 2 : Math.PI / 2) + (blade - 1.5) * 0.35 + Math.sin(seconds * 1.1 + iris.seed + blade) * 0.06
    for (let step = 0; step <= 4.5; step += 0.5) canvas.set(iris.x + Math.cos(angle) * step, iris.y + Math.sin(angle) * step * 0.8, mix(0x24502a, 0x5aa04a, step / 4.5))
  }
  if (!iris.bloom) return
  const bx = iris.x + (hash(iris.seed + 930) - 0.5) * 2
  const by = iris.y + (iris.up ? -3 : 3)
  for (const [dx, dy, color] of [[0, 0, 0x7a5ad8], [-1, 0, 0x5a3ab8], [1, 0, 0x9a7ae8], [0, -1, 0x9a7ae8], [0, 1, 0x4a2a98]] as const) canvas.set(bx + dx, by + dy, color)
  canvas.set(bx, by, 0xf0d040)
}

function top(canvas: Canvas, seconds: number, mood: Mood, layout: LanternLayout): void {
  for (const stone of layout.stones) drawStone(canvas, stone, granite, { wet: layout.inWater, tint: 0x0a1820, foam: 0xa8c8d0, shadow: (_x, _y, color) => mix(color, 0x000000, 0.45) })
  drawStoneLantern(canvas, layout.lantern.x, layout.lantern.y)
  for (const iris of layout.irises) drawIris(canvas, iris, seconds)
  drawFireflies(canvas, seconds, mood)
}

function lights(canvas: Canvas, seconds: number, mood: Mood, layout: LanternLayout): void {
  const night = darkness(mood, dusk)
  if (night <= 0) return
  for (const floater of layout.floaters) {
    const [x, y] = floatAt(layout, seconds, floater)
    glow(canvas, x + 0.5, y + 0.5, 7, floater.red ? 0xff6a3a : 0xffa040, 0.55 * night)
  }
  const { x, y } = layout.lantern
  const flicker = 0.9 + Math.sin(seconds * 7) * 0.05 + Math.sin(seconds * 13) * 0.05
  for (const [dx, dy] of [[-5, 0], [5, 0], [0, 5], [0, -5]] as const) glow(canvas, x + dx + 0.5, y + dy + 0.5, 6, 0xffb050, 0.45 * night * flicker)
  glow(canvas, x + 0.5, y + 0.5, 15, 0xff9a40, 0.35 * night * flicker)
  const moonX = layout.width * 0.8
  const moonY = layout.eddy.y - layout.eddy.ry * 0.2
  for (let dy = -4; dy <= 4; dy++) {
    const half = Math.sqrt(Math.max(0, 16 - dy * dy)) * 1.6
    for (let dx = -half; dx <= half; dx++) {
      const px = moonX + dx + Math.sin(seconds * 1.3 + dy) * 0.8
      const py = moonY + dy
      if (!layout.inWater(px, py)) continue
      const core = Math.hypot(dx / 1.6, dy) < 2.6
      if (!core && Math.sin(px * 1.3 + seconds * 2.5 + dy * 2) < 0.1) continue
      canvas.set(px, py, mix(canvas.get(px, py), 0xe8eeff, night * (core ? 0.85 : 0.45)))
    }
  }
}

export const lanterns: Place<LanternLayout> = {
  id: "lanterns",
  name: "Lantern float",
  fish: "goldfish",
  plan,
  under,
  offset: (_layout, _x, _y, deep) => [1 + deep * 2, 2 + deep * 2],
  shadow: (layout, x, y, color) => (layout.inWater(x, y) ? mix(color, 0x000000, 0.45) : color),
  sink: (_layout, _x, _y, deep) => [0x08141c, 0.06 + deep * 0.45],
  wet: (layout, x, y) => layout.inWater(x, y),
  surface,
  top,
  lights,
}
