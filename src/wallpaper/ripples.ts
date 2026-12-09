import { mix } from "../core/color.ts"
import type { Canvas } from "./canvas.ts"

export type Ripples = {
  readonly moving: boolean
  /** Keeps the waves to the water: none start on the bank and they reflect off the shore. Null makes it all water. */
  shore(wet: ((x: number, y: number) => boolean) | null): void
  drop(x: number, y: number, strength: number): void
  advance(ms: number): void
  /** Bends the pond under the waves and lights their slopes. */
  refract(canvas: Canvas): void
}

const stepsPerSecond = 30
const stepMs = 1000 / stepsPerSecond
const maxStepsPerAdvance = 4
const damping = 0.96
const restingHeight = 0.01
const dropRadius = 1.8
const bend = 1.6
const maxBend = 3
const highlight = 0xe8f6ff
const LIT = 0x1000000
const shine = 0.22

/** Waves on a height field: each pixel is pulled toward its neighbours' average and overshoots, so a drop rings outward. */
export function createRipples(width: number, height: number): Ripples {
  let current = new Float32Array(width * height)
  let previous = new Float32Array(width * height)
  let source = new Uint32Array(width * height)
  let dry: Uint8Array | null = null
  let moving = false
  let owed = 0

  const step = () => {
    let peak = 0
    for (let y = 1; y < height - 1; y++) {
      for (let x = 1; x < width - 1; x++) {
        const at = y * width + x
        if (dry?.[at]) continue
        const next = (((current[at - 1] ?? 0) + (current[at + 1] ?? 0) + (current[at - width] ?? 0) + (current[at + width] ?? 0)) / 2 - (previous[at] ?? 0)) * damping
        previous[at] = next
        peak = Math.max(peak, Math.abs(next))
      }
    }
    ;[current, previous] = [previous, current]
    if (peak < restingHeight) {
      current.fill(0)
      previous.fill(0)
      moving = false
    }
  }

  const slope = (at: number, across: number) => (current[at + across] ?? 0) - (current[at - across] ?? 0)

  return {
    get moving() {
      return moving
    },
    shore: (wet) => {
      dry = wet ? Uint8Array.from({ length: width * height }, (_, at) => (wet(at % width, Math.floor(at / width)) ? 0 : 1)) : null
      dry?.forEach((bank, at) => {
        if (!bank) return
        current[at] = 0
        previous[at] = 0
      })
    },
    drop: (x, y, strength) => {
      if (dry?.[Math.floor(y) * width + Math.floor(x)]) return
      const reach = Math.ceil(dropRadius * 3)
      for (let row = Math.max(1, Math.floor(y - reach)); row <= Math.min(height - 2, Math.ceil(y + reach)); row++) {
        for (let column = Math.max(1, Math.floor(x - reach)); column <= Math.min(width - 2, Math.ceil(x + reach)); column++) {
          const at = row * width + column
          if (dry?.[at]) continue
          current[at] = (current[at] ?? 0) + strength * Math.exp(-((column - x) ** 2 + (row - y) ** 2) / dropRadius ** 2)
        }
      }
      moving = true
    },
    advance: (ms) => {
      if (!moving) return
      owed += ms
      const steps = Math.min(maxStepsPerAdvance, Math.floor(owed / stepMs))
      owed = steps === maxStepsPerAdvance ? 0 : owed - steps * stepMs
      for (let index = 0; index < steps && moving; index++) step()
    },
    refract: (canvas) => {
      if (!moving || canvas.width !== width || canvas.height !== height) return
      if (source.length !== canvas.pixels.length) source = new Uint32Array(canvas.pixels.length)
      source.set(canvas.pixels)
      for (let y = 1; y < height - 1; y++) {
        for (let x = 1; x < width - 1; x++) {
          const at = y * width + x
          if (dry?.[at]) continue
          const across = slope(at, 1)
          const down = slope(at, width)
          if (Math.abs(across) + Math.abs(down) < restingHeight) continue
          const fromX = x + Math.max(-maxBend, Math.min(maxBend, Math.round(across * bend)))
          const fromY = y + Math.max(-maxBend, Math.min(maxBend, Math.round(down * bend)))
          const seen = source[Math.min(height - 1, Math.max(0, fromY)) * width + Math.min(width - 1, Math.max(0, fromX))] ?? 0
          if (seen & LIT) {
            canvas.pixels[at] = seen
            continue
          }
          const light = -(across + down) * shine
          canvas.pixels[at] = light > 0 ? mix(seen, highlight, Math.min(0.6, light)) : mix(seen, 0x000000, Math.min(0.35, -light))
        }
      }
    },
  }
}
