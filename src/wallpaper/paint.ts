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

/** Points one pixel apart along where a swimmer has just been, so its body bends through turns. */
export function spine(at: Path, phase: number, joints: number): Joint[] {
  const [headX, headY] = at(phase)
  const [backX, backY] = at(phase - 0.02)
  const pace = Math.max(0.01, Math.hypot(headX - backX, headY - backY) / 0.02)
  const gap = Math.min(3, 1.1 / pace)
  return Array.from({ length: joints }, (_, joint) => {
    const [x, y] = at(phase - joint * gap)
    const [nextX, nextY] = at(phase - (joint + 1) * gap)
    const length = Math.hypot(x - nextX, y - nextY) || 1
    return { x, y, normalX: -(y - nextY) / length, normalY: (x - nextX) / length }
  })
}
