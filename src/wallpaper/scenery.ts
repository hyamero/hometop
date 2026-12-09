import { mix } from "../core/color.ts"
import type { Canvas } from "./canvas.ts"
import type { Mood } from "./mood.ts"
import { band, disc, ellipse, fbm, hash } from "./paint.ts"
import type { Box, Point } from "./swimmers.ts"

export type Tones4 = readonly [dark: number, mid: number, base: number, light: number]
export type Pad = { x: number; y: number; radius: number; notch: number }
export type PadShadow = { dx: number; dy: number; paint: (x: number, y: number, color: number) => number }

export function drawPad(canvas: Canvas, pad: Pad, [dark, mid, base, light]: Tones4, shadow: PadShadow | null): void {
  if (shadow) disc(canvas, pad.x + shadow.dx, pad.y + shadow.dy, pad.radius, (x, y, color) => shadow.paint(x, y, color))
  disc(canvas, pad.x, pad.y, pad.radius, (_x, _y, color, dx, dy) => {
    const distance = Math.hypot(dx, dy)
    const turn = Math.abs(((Math.atan2(dy, dx) - pad.notch + Math.PI * 3) % (Math.PI * 2)) - Math.PI)
    if (turn < 0.34 && distance > 0.7) return color
    const lit = -(dx + dy) / (pad.radius * 1.41)
    if (distance > pad.radius - 1) return lit > 0.15 ? base : dark
    if (lit > 0.32) return light
    if (lit < -0.4) return mid
    return base
  })
}

/** After dark the petals keep a little light, so they still read against the black water. */
export function drawBlossom(canvas: Canvas, x: number, y: number, big: boolean, night: number): void {
  const petal = 0xf3f5ec
  const shade = 0xc4cdbd
  const glows = night > 0.3
  const put = (px: number, py: number, color: number) => (glows ? canvas.light(px, py, mix(color, 0x5a6c96, 0.55)) : canvas.set(px, py, color))
  for (const [dx, dy] of [[0, -1], [-1, 0], [1, 0], [0, 1]] as const) put(x + dx, y + dy, dy > 0 || dx > 0 ? mix(petal, shade, 0.4) : petal)
  if (big) for (const [dx, dy] of [[-1, -1], [1, -1], [-1, 1], [1, 1]] as const) put(x + dx, y + dy, dx + dy > 0 ? shade : mix(petal, shade, 0.3))
  if (glows) canvas.light(x, y, 0xffe08a)
  else canvas.set(x, y, 0xffd45a)
}

export function drawFireflies(canvas: Canvas, seconds: number, mood: Mood): void {
  const dark = Math.max(0, (0.6 - mood.daylight) / 0.6)
  if (dark <= 0) return
  for (let index = 0; index < 9; index++) {
    const blink = Math.max(0, Math.sin(seconds * 1.7 + index * 2.3)) * dark
    if (blink < 0.15) continue
    const x = hash(index + 50) * canvas.width + Math.sin(seconds * 0.35 + index * 2) * 5
    const y = hash(index + 80) * canvas.height + Math.cos(seconds * 0.28 + index) * 3
    canvas.light(x, y, mix(0x1a2a20, 0xfff6a8, blink))
    canvas.light(x + 1, y, mix(0x1a2a20, 0xfff6a8, blink * 0.45))
    canvas.light(x, y - 1, mix(0x1a2a20, 0xfff6a8, blink * 0.45))
  }
}

export type Shore = {
  /** The first water row and the first bank row below the water, per column. */
  shoreAt(x: number): Point
  inWater(x: number, y: number): boolean
  /** Where fish swim: the water band across the middle of the pond. */
  box: Box
}

export function shoreline(width: number, height: number, seed: number, shape: { top: Point; bottom: Point; corner: number }): Shore {
  const corner = (x: number) => Math.max(0, 1 - Math.min(x, width - 1 - x) / 24) ** 2
  const top = Array.from({ length: width }, (_, x) => shape.top[0] + fbm(x * 0.07, 0.5, seed) * shape.top[1] + corner(x) * shape.corner)
  const bottom = Array.from({ length: width }, (_, x) => height - (shape.bottom[0] + fbm(x * 0.07, 3.5, seed + 1) * shape.bottom[1] + corner(x) * shape.corner))
  const shoreAt = (x: number): Point => {
    const column = Math.max(0, Math.min(width - 1, Math.round(x)))
    return [top[column] ?? 0, bottom[column] ?? height]
  }
  const inWater = (x: number, y: number) => {
    const [high, low] = shoreAt(x)
    return y >= high && y < low
  }
  const from = Math.round(width * 0.2)
  const to = Math.max(from + 1, Math.round(width * 0.8))
  const highest = Math.min(...top.slice(from, to))
  const lowest = Math.max(...bottom.slice(from, to))
  return { shoreAt, inWater, box: { x: 0, y: highest + 1, width, height: Math.max(8, lowest - highest - 2) } }
}

export type Stone = { x: number; y: number; rx: number; ry: number; seed: number }
export type StoneFinish = {
  moss?: Point
  /** Where the stone stands in water: its lower half takes the water's tint and a ring of foam. */
  wet?: (x: number, y: number) => boolean
  tint?: number
  foam?: number
  shadow?: (x: number, y: number, color: number) => number
}

export function drawStone(canvas: Canvas, stone: Stone, tones: readonly [number, ...number[]], { moss, wet, tint, foam, shadow }: StoneFinish = {}): void {
  if (shadow) ellipse(canvas, stone.x + 1.5, stone.y + 1.5, stone.rx, stone.ry, (x, y, color) => shadow(x, y, color))
  ellipse(canvas, stone.x, stone.y, stone.rx, stone.ry, (x, y, _color, nx, ny) => {
    const nz = Math.sqrt(Math.max(0, 1 - nx * nx - ny * ny))
    const light = -0.55 * nx - 0.6 * ny + 0.58 * nz
    const grain = (hash(x * 3.7 + y * 9.1 + stone.seed) - 0.5) * 0.18
    let color = band(tones, light * 0.85 + 0.15 + grain, x, y, 0.6)
    if (moss && ny < -0.2 && fbm(x * 0.5, y * 0.7, stone.seed) > 0.52) color = light > 0.45 ? moss[1] : moss[0]
    if (wet && tint !== undefined && wet(x, y) && ny > 0.05) color = mix(color, tint, 0.55)
    return color
  })
  if (foam === undefined || !wet) return
  const steps = Math.round(stone.rx * 8)
  for (let step = 0; step < steps; step++) {
    const angle = (step / steps) * Math.PI
    const x = stone.x + Math.cos(angle) * (stone.rx + 0.6)
    const y = stone.y + Math.sin(angle) * (stone.ry + 0.6)
    if (wet(x, y)) canvas.set(x, y, mix(canvas.get(x, y), foam, 0.32))
  }
}

export type Frond = { x: number; y: number; angle: number; length: number; seed: number }

/** With `castShadow`, hands each of its pixels to it instead of painting them, to draw the frond's shadow. */
export function drawFern(canvas: Canvas, frond: Frond, seconds: number, tones: readonly [stem: number, leaf: number, tip: number], castShadow?: (x: number, y: number) => void): void {
  const sway = Math.sin(seconds * 0.9 + frond.seed) * 0.06
  const paint = (x: number, y: number, color: number) => (castShadow ? castShadow(x, y) : canvas.set(x, y, color))
  for (let step = 0; step <= frond.length; step += 0.5) {
    const curl = frond.angle + sway + (step / frond.length) * 0.35
    const x = frond.x + Math.cos(frond.angle + sway) * step + Math.cos(curl) * 0.2
    const y = frond.y + Math.sin(frond.angle + sway) * step * 0.7
    const leaflet = Math.max(0.5, (1 - step / frond.length) * 2.6)
    const acrossX = -Math.sin(curl)
    const acrossY = Math.cos(curl) * 0.7
    paint(x, y, tones[0])
    if (Math.round(step * 2) % 2 !== 0) continue
    for (let reach = 0.5; reach <= leaflet; reach += 0.5) {
      const tone = reach > leaflet - 0.6 ? tones[2] : tones[1]
      paint(x + acrossX * reach, y + acrossY * reach + 0.3, tone)
      paint(x - acrossX * reach, y - acrossY * reach + 0.3, tone)
    }
  }
}

export function fernShadow(canvas: Canvas, wet: (x: number, y: number) => boolean, strength: number): (x: number, y: number) => void {
  return (x, y) => {
    if (wet(x + 2, y + 2)) canvas.set(x + 2, y + 2, mix(canvas.get(x + 2, y + 2), 0x020a08, strength))
  }
}
