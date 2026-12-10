import { mix } from "../../core/color.ts"
import type { Canvas } from "../canvas.ts"
import { band, clamp01, hash, noise } from "../paint.ts"
import type { Scene } from "../scenes.ts"
import { createTouches } from "../touches.ts"

const LIT = 0x1000000
const space = 0x0b0a12
const sky = [space, 0x1a1238, 0x2c1a6e, 0x4a33b8, 0x8c7ae0, 0xcfc4f4, 0xf6f1fb] as const
const rim = [0x0c0b10, 0x1c100d, 0x3d1d12, 0x73391b, 0xb86a3a, 0xe9c4a0] as const
const rays = [0x3a1a10, 0x6b3518, 0xa8622f, 0xd9a070, 0xf6e2c8] as const
const pulseSeconds = 2.4
const pulseSpeed = 46

type Layout = {
  width: number
  height: number
  base: Uint32Array
  /** The planet's centre and radius, and the sun sitting on its edge. */
  cx: number
  cy: number
  radius: number
  sunX: number
  sunY: number
  reach: number
}

function plan(width: number, height: number): Layout {
  const radius = Math.max(width * 1.15, height * 3)
  const cx = width * 0.58
  const cy = height * 0.6 + radius
  const sunX = width * 0.28
  const sunY = cy - Math.sqrt(Math.max(0, radius * radius - (sunX - cx) ** 2))
  const thick = Math.max(2, height * 0.09)
  const reach = Math.max(6, Math.min(width * 0.2, height * 0.75))
  const base = new Uint32Array(width * height)
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const edge = Math.hypot(x + 0.5 - cx, y + 0.5 - cy) - radius
      const near = Math.exp(-Math.abs(x - sunX) / (width * 0.55))
      let color: number
      if (edge > 0) {
        const glow = Math.exp(-edge / thick) * (0.62 + 0.38 * near) + (noise(x * 0.3, y * 0.3, 90) - 0.5) * 0.06
        color = band(sky, glow, x, y, 1.1)
        if (glow < 0.08 && hash(x * 0.917 + y * 13.7) > 0.988) color = mix(space, 0xc8c8e0, 0.3 + hash(x + y * 2.3) * 0.5)
      } else {
        color = band(rim, Math.exp(edge / (thick * 0.22)) * (0.5 + 0.5 * near), x, y, 1)
      }
      const core = Math.exp(-Math.hypot(x + 0.5 - sunX, (y + 0.5 - sunY) * 1.4) / (reach * 0.16))
      if (core > 0.04) color = mix(color, 0xfff8ee, clamp01(core * 1.6))
      base[y * width + x] = color | LIT
    }
  }
  return { width, height, base, cx, cy, radius, sunX, sunY, reach }
}

/** Rays step between a few strengths, so a slow turn rewrites only the cells at their edges. */
function drawRays(canvas: Canvas, layout: Layout, seconds: number): void {
  const { sunX, sunY, reach } = layout
  const turn = seconds * 0.035
  for (let y = Math.max(0, Math.floor(sunY - reach)); y < Math.min(canvas.height, Math.ceil(sunY + reach)); y++) {
    for (let x = Math.max(0, Math.floor(sunX - reach)); x < Math.min(canvas.width, Math.ceil(sunX + reach)); x++) {
      const dx = x + 0.5 - sunX
      const dy = y + 0.5 - sunY
      const distance = Math.hypot(dx, dy) / reach
      if (distance >= 1) continue
      const angle = Math.atan2(dy, dx)
      const spokes = (0.5 + 0.5 * Math.cos(angle * 11 + turn + noise(angle * 3, 0, 91) * 2)) ** 1.5
      const fine = (0.5 + 0.5 * Math.cos(angle * 27 - turn * 1.7)) ** 3
      const halo = (1 - distance) ** 2.2
      const strength = Math.round((halo * 0.55 + (spokes * 0.6 + fine * 0.25) * (1 - distance) ** 1.4) * 5) / 5
      if (strength < 0.1) continue
      canvas.light(x, y, mix(canvas.get(x, y), band(rays, strength, x, y, 0.8), Math.min(0.85, strength)))
    }
  }
}

/** Two glints run along the planet's edge away from where it was clicked. */
function drawPulse(canvas: Canvas, layout: Layout, x: number, y: number, age: number): void {
  const { cx, cy, radius } = layout
  const start = Math.atan2(y - cy, x - cx)
  const fade = 1 - age / pulseSeconds
  for (const side of [-1, 1]) {
    for (let trail = 0; trail < 8; trail++) {
      const angle = start + (side * (age * pulseSpeed - trail * 1.2)) / radius
      const px = cx + Math.cos(angle) * (radius + 1)
      const py = cy + Math.sin(angle) * (radius + 1)
      canvas.light(px, py, mix(canvas.get(px, py), 0xffffff, fade * (1 - trail / 8)))
    }
  }
}

/** A planet's lit edge and a sunrise over it, worked out once per size, with the rays turning slowly. A click sends glints along the edge. */
export function createOrbit(): Scene {
  let layout: Layout | null = null
  const pulses = createTouches(pulseSeconds)
  return {
    id: "orbit",
    name: "Orbit",
    touch: (x, y) => pulses.add(x, y),
    busy: () => pulses.busy,
    draw: (canvas, seconds) => {
      if (!layout || layout.width !== canvas.width || layout.height !== canvas.height) layout = plan(canvas.width, canvas.height)
      canvas.pixels.set(layout.base)
      drawRays(canvas, layout, seconds)
      for (const pulse of pulses.at(seconds)) drawPulse(canvas, layout, pulse.x, pulse.y, pulse.age)
    },
  }
}
