import type { Canvas } from "./canvas.ts"
import type { FishKind } from "./fish.ts"
import type { Mood } from "./mood.ts"
import { stepper } from "./paint.ts"
import type { Scene } from "./scenes.ts"
import { species } from "./species/index.ts"
import type { Box, Point, Swimmers } from "./swimmers.ts"

export type Layout = {
  width: number
  height: number
  box: Box
  /** A current running right to left, in pixels per unit of swim phase. */
  flow?: number
}

type Layer<L> = (canvas: Canvas, seconds: number, mood: Mood, layout: L) => void

/**
 * A place for fish, painted in layers around them: `under` is the bottom of the pond, `veil` the water over the
 * deepest swimmers, `surface` floats on the water over the fish but under the ducks, and `top` is everything above
 * the water.
 */
export type Place<L extends Layout> = {
  id: string
  name: string
  /** The fish drawn for this place, shown when the fish setting is `auto`. */
  fish: FishKind
  weather?: "snow"
  pace?: number
  /** Lays the place out for a canvas size. Runs once per size, so it can afford per-pixel work. */
  plan(width: number, height: number): L
  under: Layer<L>
  /** How far a shadow falls from a swimmer at a depth. */
  offset(layout: L, x: number, y: number, deep: number): Point
  shadow(layout: L, x: number, y: number, color: number): number
  /** The water's colour over a swimmer, and how much of it shows at a depth. */
  sink(layout: L, x: number, y: number, deep: number): readonly [tint: number, amount: number]
  wet?(layout: L, x: number, y: number): boolean
  veil?: Layer<L>
  surface?: Layer<L>
  top?: Layer<L>
  lights?: Layer<L>
}

export type Pond = Scene & { fish: FishKind; stock(kind: FishKind): void }

const bigPond = 3000

export function createPond<L extends Layout>(place: Place<L>): Pond {
  const tick = stepper()
  let phase = 0
  let layout: L | null = null
  let kind = place.fish
  let swimmers: Swimmers | null = null
  return {
    id: place.id,
    name: place.name,
    surface: "water",
    weather: place.weather,
    fish: place.fish,
    stock: (next) => {
      if (next === kind) return
      kind = next
      swimmers = null
    },
    draw: (canvas, seconds, mood) => {
      const step = tick(seconds) * (0.45 + 0.55 * mood.daylight) * 0.6 * (place.pace ?? 1)
      phase += step
      if (!layout || layout.width !== canvas.width || layout.height !== canvas.height) {
        layout = place.plan(canvas.width, canvas.height)
        swimmers = null
      }
      const plan = layout
      swimmers ??= species[kind].create(plan.box, { big: canvas.width * canvas.height > bigPond, flow: plan.flow ?? 0, seed: 0 })
      swimmers.update(phase, seconds, step)
      const shade = { offset: (x: number, y: number, deep: number) => place.offset(plan, x, y, deep), paint: (x: number, y: number, color: number) => place.shadow(plan, x, y, color) }
      const sink = (x: number, y: number, deep: number) => place.sink(plan, x, y, deep)
      const wet = (x: number, y: number) => place.wet?.(plan, x, y) ?? true
      place.under(canvas, seconds, mood, plan)
      swimmers.shadows(canvas, shade)
      place.veil?.(canvas, seconds, mood, plan)
      swimmers.draw(canvas, seconds, sink, "under", wet)
      place.surface?.(canvas, seconds, mood, plan)
      swimmers.draw(canvas, seconds, sink, "surface", wet)
      place.top?.(canvas, seconds, mood, plan)
    },
    lights: (canvas, seconds, mood) => {
      if (layout) place.lights?.(canvas, seconds, mood, layout)
    },
    wet: (x, y) => (layout ? (place.wet?.(layout, x, y) ?? true) : true),
  }
}
