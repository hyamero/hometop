import type { Canvas } from "./canvas.ts"

export function hash(seed: number): number {
  const value = Math.sin(seed * 12.9898 + 78.233) * 43758.5453
  return value - Math.floor(value)
}

export const clamp01 = (value: number) => (value < 0 ? 0 : value > 1 ? 1 : value)

export function smoothstep(value: number): number {
  const t = clamp01(value)
  return t * t * (3 - 2 * t)
}

export function pick<T>(list: readonly [T, ...T[]], index: number): T {
  return list[((Math.floor(index) % list.length) + list.length) % list.length] ?? list[0]
}

export function noise(x: number, y: number, seed: number): number {
  const ix = Math.floor(x)
  const iy = Math.floor(y)
  const sx = smoothstep(x - ix)
  const sy = smoothstep(y - iy)
  const at = (cx: number, cy: number) => hash(cx * 157.1 + cy * 311.7 + seed * 74.7)
  const a = at(ix, iy)
  const b = at(ix + 1, iy)
  const c = at(ix, iy + 1)
  const d = at(ix + 1, iy + 1)
  return a + (b - a) * sx + (c - a) * sy + (a - b - c + d) * sx * sy
}

export function fbm(x: number, y: number, seed: number): number {
  return noise(x, y, seed) * 0.65 + noise(x * 2.1 + 5.3, y * 2.1 + 1.7, seed + 1) * 0.35
}

const bayer = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5]

/** Picks a tone for a 0–1 value, dithering across tone edges in a 4×4 Bayer pattern so gradients stay pixel-art flat. */
export function band(tones: readonly [number, ...number[]], value: number, x: number, y: number, spread: number): number {
  const threshold = ((bayer[(Math.floor(y) & 3) * 4 + (Math.floor(x) & 3)] ?? 0) + 0.5) / 16 - 0.5
  const index = Math.round(clamp01(value) * (tones.length - 1) + threshold * spread)
  return tones[Math.max(0, Math.min(tones.length - 1, index))] ?? tones[0]
}

export type Paint = (x: number, y: number, color: number, across: number, down: number) => number

/** `across` and `down` are the pixel's offset from the centre. */
export function disc(canvas: Canvas, cx: number, cy: number, radius: number, paint: Paint): void {
  const reach = radius * radius
  for (let y = Math.floor(cy - radius); y <= Math.ceil(cy + radius); y++) {
    for (let x = Math.floor(cx - radius); x <= Math.ceil(cx + radius); x++) {
      const dx = x + 0.5 - cx
      const dy = y + 0.5 - cy
      if (dx * dx + dy * dy <= reach) canvas.set(x, y, paint(x, y, canvas.get(x, y), dx, dy))
    }
  }
}

/** `across` and `down` run from -1 to 1 over the ellipse. */
export function ellipse(canvas: Canvas, cx: number, cy: number, rx: number, ry: number, paint: Paint): void {
  for (let y = Math.floor(cy - ry); y <= Math.ceil(cy + ry); y++) {
    for (let x = Math.floor(cx - rx); x <= Math.ceil(cx + rx); x++) {
      const dx = (x + 0.5 - cx) / rx
      const dy = (y + 0.5 - cy) / ry
      if (dx * dx + dy * dy <= 1) canvas.set(x, y, paint(x, y, canvas.get(x, y), dx, dy))
    }
  }
}

/** An ellipse turned by `angle`; `along` and `across` run from -1 to 1 in its own frame. */
export function blob(canvas: Canvas, cx: number, cy: number, rx: number, ry: number, angle: number, paint: Paint): void {
  const reach = Math.max(rx, ry)
  const cos = Math.cos(angle)
  const sin = Math.sin(angle)
  for (let y = Math.floor(cy - reach); y <= Math.ceil(cy + reach); y++) {
    for (let x = Math.floor(cx - reach); x <= Math.ceil(cx + reach); x++) {
      const dx = x + 0.5 - cx
      const dy = y + 0.5 - cy
      const along = (dx * cos + dy * sin) / rx
      const across = (-dx * sin + dy * cos) / ry
      if (along * along + across * across <= 1) canvas.set(x, y, paint(x, y, canvas.get(x, y), along, across))
    }
  }
}

export function line(canvas: Canvas, x0: number, y0: number, x1: number, y1: number, color: number): void {
  const steps = Math.max(1, Math.ceil(Math.hypot(x1 - x0, y1 - y0) * 2))
  for (let step = 0; step <= steps; step++) canvas.set(x0 + ((x1 - x0) * step) / steps, y0 + ((y1 - y0) * step) / steps, color)
}

export type Round = { x: number; y: number; radius: number }

/** Darkens each pixel under a set of overlapping discs once, so where they overlap the shadow does not deepen. */
export function shadowOf(canvas: Canvas, rounds: readonly Round[], dx: number, dy: number, paint: (x: number, y: number, color: number) => number): void {
  const seen = new Set<number>()
  for (const round of rounds) {
    const cx = round.x + dx
    const cy = round.y + dy
    const reach = round.radius * round.radius
    for (let y = Math.floor(cy - round.radius); y <= Math.ceil(cy + round.radius); y++) {
      for (let x = Math.floor(cx - round.radius); x <= Math.ceil(cx + round.radius); x++) {
        const ex = x + 0.5 - cx
        const ey = y + 0.5 - cy
        const key = y * 8192 + x
        if (ex * ex + ey * ey > reach || seen.has(key)) continue
        seen.add(key)
        canvas.set(x, y, paint(x, y, canvas.get(x, y)))
      }
    }
  }
}

/** Adds light around a point, fading to nothing at `radius`. Runs after grading, so it brightens the night. */
export function glow(canvas: Canvas, cx: number, cy: number, radius: number, color: number, strength: number): void {
  if (strength <= 0) return
  for (let y = Math.floor(cy - radius); y <= Math.ceil(cy + radius); y++) {
    for (let x = Math.floor(cx - radius); x <= Math.ceil(cx + radius); x++) {
      const distance = Math.hypot(x + 0.5 - cx, y + 0.5 - cy)
      if (distance > radius) continue
      const share = strength * (1 - distance / radius) ** 2
      const below = canvas.get(x, y)
      const add = (shift: number) => Math.min(255, Math.round(((below >> shift) & 255) + ((color >> shift) & 255) * share)) << shift
      canvas.set(x, y, add(16) | add(8) | add(0))
    }
  }
}

/** Seconds since the last frame, kept small so a sleeping laptop does not fling the fish across the pond. */
export function stepper(): (seconds: number) => number {
  let last: number | null = null
  return (seconds) => {
    const delta = last === null ? 0 : Math.max(0, Math.min(0.25, seconds - last))
    last = seconds
    return delta
  }
}

export type Joint = { x: number; y: number; normalX: number; normalY: number }
type Path = (phase: number) => readonly [number, number]

const traceStep = 0.01
const traceLimit = 20_000

/** Points one pixel apart along where a swimmer has just been, so its body bends through turns and never comes apart. */
export function spine(at: Path, phase: number, joints: number): Joint[] {
  const points: (readonly [number, number])[] = [at(phase)]
  let [lastX, lastY] = at(phase)
  let travelled = 0
  for (let step = 1; step <= traceLimit && points.length < joints + 1; step++) {
    const [x, y] = at(phase - step * traceStep)
    const length = Math.hypot(x - lastX, y - lastY)
    while (length > 0 && travelled + length >= points.length && points.length < joints + 1) {
      const share = (points.length - travelled) / length
      points.push([lastX + (x - lastX) * share, lastY + (y - lastY) * share])
    }
    travelled += length
    lastX = x
    lastY = y
  }
  while (points.length < joints + 1) {
    const [x, y] = points.at(-1) ?? [0, 0]
    const [beforeX, beforeY] = points.at(-2) ?? [x + 1, y]
    points.push([x + (x - beforeX || -1), y + (y - beforeY)])
  }
  return points.slice(0, joints).map(([x, y], index) => {
    const [nextX, nextY] = points[index + 1] ?? [x - 1, y]
    const length = Math.hypot(x - nextX, y - nextY) || 1
    return { x, y, normalX: -(y - nextY) / length, normalY: (x - nextX) / length }
  })
}
