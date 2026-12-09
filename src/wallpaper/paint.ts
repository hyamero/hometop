import type { Canvas } from "./canvas.ts"

export function hash(seed: number): number {
  const value = Math.sin(seed * 12.9898 + 78.233) * 43758.5453
  return value - Math.floor(value)
}

export function disc(canvas: Canvas, cx: number, cy: number, radius: number, paint: (x: number, y: number, color: number) => number): void {
  const reach = radius * radius
  for (let y = Math.floor(cy - radius); y <= Math.ceil(cy + radius); y++) {
    for (let x = Math.floor(cx - radius); x <= Math.ceil(cx + radius); x++) {
      const dx = x + 0.5 - cx
      const dy = y + 0.5 - cy
      if (dx * dx + dy * dy <= reach) canvas.set(x, y, paint(x, y, canvas.get(x, y)))
    }
  }
}

export function ellipse(canvas: Canvas, cx: number, cy: number, rx: number, ry: number, paint: (x: number, y: number, color: number) => number): void {
  for (let y = Math.floor(cy - ry); y <= Math.ceil(cy + ry); y++) {
    for (let x = Math.floor(cx - rx); x <= Math.ceil(cx + rx); x++) {
      const dx = (x + 0.5 - cx) / rx
      const dy = (y + 0.5 - cy) / ry
      if (dx * dx + dy * dy <= 1) canvas.set(x, y, paint(x, y, canvas.get(x, y)))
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
