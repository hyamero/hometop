import { mix } from "../../core/color.ts"
import type { Canvas } from "../canvas.ts"
import type { Mood } from "../mood.ts"
import { band, disc, fbm, hash, pick, smoothstep } from "../paint.ts"
import type { Layout, Place } from "../pond.ts"
import { drawBlossom, drawFireflies, drawPad, type Pad, type Tones4 } from "../scenery.ts"

const padTones: [Tones4, ...Tones4[]] = [
  [0x1c4a24, 0x2c6e30, 0x3f913b, 0x6cc256],
  [0x1a4428, 0x285f35, 0x367f42, 0x5fae5a],
  [0x24502a, 0x3a7a31, 0x52a03c, 0x88d063],
]
const water = [0x040c12, 0x07141b, 0x0b1d25, 0x10282f, 0x163338] as const

type LilyPad = Pad & { tones: Tones4; flower: boolean; stem: number; drift: number }
type LilyLayout = Layout & {
  /** Darker channels winding through the water, added to its depth. */
  channel: Float64Array
  sparkles: { x: number; y: number; phase: number }[]
  pads: LilyPad[]
  drifting: LilyPad[]
  sunken: { x: number; y: number; radius: number }[]
  weed: { x: number; y: number; big: boolean }[]
}

function plan(width: number, height: number): LilyLayout {
  const clusters = Math.max(2, Math.round((width * height) / 1800))
  const pads: LilyPad[] = []
  for (let cluster = 0; cluster < clusters; cluster++) {
    const cx = ((cluster + 0.25 + hash(cluster + 1) * 0.5) / clusters) * width
    const cy = (0.15 + hash(cluster + 7) * 0.7) * height
    const spread = 7 + hash(cluster + 3) * 6
    const count = 4 + Math.floor(hash(cluster + 5) * 5)
    for (let placed = 0, tries = 0; placed < count && tries < 60; tries++) {
      const seed = cluster * 31 + tries
      const angle = hash(seed + 0.1) * Math.PI * 2
      const reach = Math.sqrt(hash(seed + 0.2)) * spread
      const x = cx + Math.cos(angle) * reach * 1.7
      const y = cy + Math.sin(angle) * reach * 0.75
      const radius = 2 + hash(seed + 0.3) * 3.4
      if (pads.some((pad) => Math.hypot(pad.x - x, pad.y - y) < (pad.radius + radius) * 0.78)) continue
      placed++
      pads.push({ x, y, radius, notch: hash(seed + 0.4) * Math.PI * 2, tones: pick(padTones, hash(seed + 0.5) * padTones.length), flower: hash(seed + 0.6) > 0.72, stem: hash(seed + 0.7) * Math.PI * 2, drift: hash(seed + 0.8) * 6 })
    }
  }
  for (let index = 0; index < Math.round((width * height) / 1500); index++) {
    pads.push({ x: hash(index + 200) * width, y: hash(index + 230) * height, radius: 1.4 + hash(index + 260) * 1.4, notch: hash(index + 290) * Math.PI * 2, tones: pick(padTones, index), flower: false, stem: hash(index + 320) * Math.PI * 2, drift: hash(index + 350) * 6 })
  }
  const sunken = Array.from({ length: Math.round((width * height) / 1100) }, (_, index) => ({ x: hash(index + 400) * width, y: hash(index + 430) * height, radius: 1.8 + hash(index + 460) * 2.2 }))
  const weed = pads.length === 0 ? [] : Array.from({ length: Math.round((width * height) / 400) }, (_, index) => {
    const pad = pads[Math.floor(hash(index + 500) * pads.length)] ?? { x: 0, y: 0, radius: 0 }
    const angle = hash(index + 530) * Math.PI * 2
    const reach = pad.radius + 1 + hash(index + 545) * 4
    return { x: pad.x + Math.cos(angle) * reach * 1.4, y: pad.y + Math.sin(angle) * reach * 0.8, big: hash(index + 560) > 0.7 }
  })
  const channel = new Float64Array(width * height)
  const sparkles: LilyLayout["sparkles"] = []
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      channel[y * width + x] = Math.abs(fbm(x * 0.02, y * 0.05, 9) - 0.5) < 0.05 ? 0.12 : 0
      const phase = hash(x * 7.13 + y * 13.7)
      if (phase > 0.994) sparkles.push({ x, y, phase })
    }
  }
  return { width, height, channel, sparkles, pads, drifting: pads, sunken, weed, box: { x: 0, y: 0, width, height } }
}

function under(canvas: Canvas, seconds: number, _mood: Mood, layout: LilyLayout): void {
  const { width, height } = canvas
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const depth = fbm(x * 0.035 + seconds * 0.01, y * 0.08, 3)
      canvas.set(x, y, band(water, depth * 1.15 - 0.12 + (layout.channel[y * width + x] ?? 0), x, y, 0.8))
    }
  }
  for (const { x, y, phase } of layout.sparkles) {
    if (Math.sin(seconds * 1.6 + phase * 900) > 0.55) canvas.set(x, y, mix(canvas.get(x, y), 0x8fd0d8, 0.4))
  }
  for (const leaf of layout.sunken) disc(canvas, leaf.x, leaf.y, leaf.radius, (_x, _y, color) => mix(color, 0x24482c, 0.35))
  layout.drifting = layout.pads.map((pad) => ({ ...pad, x: pad.x + Math.sin(seconds * 0.12 + pad.drift) * 0.6 }))
  for (const pad of layout.drifting) {
    if (pad.radius < 2.6) continue
    const length = pad.radius * 2.2 + 4
    let { x, y } = pad
    for (let step = 0; step < length; step += 0.5) {
      const bend = pad.stem + Math.sin(step * 0.28 + pad.drift + seconds * 0.4) * 0.7
      x += Math.cos(bend) * 0.5
      y += Math.sin(bend) * 0.32
      canvas.set(x, y, mix(0x7a3a2a, canvas.get(x, y), 0.35 + (step / length) * 0.45))
    }
  }
}

const padShadow = { dx: 1, dy: 2, paint: (_x: number, _y: number, color: number) => mix(color, 0x01060a, 0.55) }

function surface(canvas: Canvas, _seconds: number, mood: Mood, layout: LilyLayout): void {
  for (const pad of layout.drifting) drawPad(canvas, pad, pad.tones, padShadow)
  for (const speck of layout.weed) {
    canvas.set(speck.x, speck.y, 0x5aa83e)
    if (speck.big) canvas.set(speck.x + 1, speck.y, 0x3f8a32)
  }
  for (const pad of layout.drifting) if (pad.flower) drawBlossom(canvas, pad.x - 0.5, pad.y - 0.5, pad.radius > 3.4, 1 - mood.daylight)
}

function drawReeds(canvas: Canvas, seconds: number): void {
  const { width, height } = canvas
  const blades = Math.round(height * 0.45)
  for (let blade = 0; blade < blades; blade++) {
    const angle = Math.PI + 0.35 + (blade / blades) * 1.05 + (hash(blade + 600) - 0.5) * 0.12
    const length = 9 + hash(blade + 630) * (height * 0.32)
    for (let step = 0; step <= length; step += 0.5) {
      const bend = angle + Math.sin(seconds * 1.1 + blade) * (step / length) * 0.1 + (step / length) * 0.25
      canvas.set(width + 2 + Math.cos(bend) * step, height + 2 + Math.sin(bend) * step, mix(0x2a5a22, 0x7cc650, step / length))
    }
    if (hash(blade + 660) <= 0.62) continue
    const tip = angle + Math.sin(seconds * 1.1 + blade) * 0.1 + 0.25
    canvas.set(width + 2 + Math.cos(tip) * length, height + 2 + Math.sin(tip) * length, 0x7d97ff)
    canvas.set(width + 3 + Math.cos(tip) * length, height + 2 + Math.sin(tip) * length, 0x4d64d8)
  }
}

function drawDragonfly(canvas: Canvas, seconds: number): void {
  const { width, height } = canvas
  const clock = seconds * 0.22
  const leg = Math.floor(clock)
  const ease = smoothstep((clock - leg - 0.7) / 0.3)
  const spot = (stop: number) => [10 + hash(stop * 3.1) * (width - 20), 5 + hash(stop * 5.7) * (height - 10)] as const
  const [fromX, fromY] = spot(leg)
  const [toX, toY] = spot(leg + 1)
  const x = fromX + (toX - fromX) * ease + Math.sin(seconds * 3.1) * 0.6
  const y = fromY + (toY - fromY) * ease + Math.cos(seconds * 2.3) * 0.4
  const heading = Math.atan2(toY - fromY, toX - fromX)
  const ax = Math.cos(heading)
  const ay = Math.sin(heading)
  for (let step = -2; step <= 2; step++) canvas.set(x + ax * step + 3, y + ay * step + 4, mix(canvas.get(x + ax * step + 3, y + ay * step + 4), 0x000000, 0.35))
  const wingbeat = Math.sin(seconds * 40) > 0 ? 0.55 : 0.3
  for (const offset of [0.6, -0.6]) {
    for (const side of [-1, 1]) {
      for (let reach = 1; reach <= 2; reach++) {
        const wx = x + ax * offset - ay * side * reach
        const wy = y + ay * offset + ax * side * reach * 0.8
        canvas.set(wx, wy, mix(canvas.get(wx, wy), 0xd8f0f6, wingbeat))
      }
    }
  }
  for (let step = -2; step <= 1; step++) canvas.set(x + ax * step, y + ay * step, step === 1 ? 0x1d5a6a : 0x3cc0cf)
}

export const lily: Place<LilyLayout> = {
  id: "lily",
  name: "Lily cover",
  fish: "koi",
  plan,
  under,
  offset: (_layout, _x, _y, deep) => [1 + (0.03 + deep * 0.5) * 3, 2 + (0.03 + deep * 0.5) * 3],
  shadow: (_layout, _x, _y, color) => mix(color, 0x000000, 0.4),
  sink: (_layout, _x, _y, deep) => [0x0a1c24, 0.03 + deep * 0.5],
  surface,
  top: (canvas, seconds, mood) => {
    drawReeds(canvas, seconds)
    drawDragonfly(canvas, seconds)
    drawFireflies(canvas, seconds, mood)
  },
}
