import { mix } from "../core/color.ts"
import type { Canvas } from "./canvas.ts"
import { disc, hash, type Joint, type Round, shadowOf, spine } from "./paint.ts"

export type Box = { x: number; y: number; width: number; height: number }
export type Point = readonly [number, number]
/** Where a swimmer's shadow falls and how it darkens what is under it. */
export type Shade = { offset(x: number, y: number, deep: number): Point; paint(x: number, y: number, color: number): number }
/** The water's colour over a swimmer at a depth, and how much of it shows. */
export type Sink = (x: number, y: number, deep: number) => readonly [tint: number, amount: number]
export type Wet = (x: number, y: number) => boolean
/** Fish swim under the floating leaves; ducks paddle on top of them. */
export type Layer = "under" | "surface"

export type Swimmers = {
  update(phase: number, seconds: number, step: number): void
  shadows(canvas: Canvas, shade: Shade): void
  draw(canvas: Canvas, seconds: number, sink: Sink, layer: Layer, wet: Wet): void
}

/** `flow` is the current in pixels per unit of phase; swimmers face into it and hold their place. */
export type Stocking = { big: boolean; flow: number; seed: number; count?: number }
export type Species = { create(box: Box, stocking: Stocking): Swimmers }

export type Path = { at(phase: number): Point; shift(phase: number): number }
export type Part = Joint & { radius: number }
export type Tone = (color: number) => number

/**
 * A slow figure-of-eight through the box. In a current the path runs upstream at the current's speed and `shift`
 * carries it back, so a swimmer faces upstream while holding its place.
 */
export function roamer(index: number, box: Box, flow: number, pace: number): Path {
  const speed = (0.09 + hash(index + 11) * 0.05) * pace
  const across = 1 + (index % 2) * 0.5
  const down = 1.3 + (index % 3) * 0.4
  const cy = box.y + box.height / 2
  const ry = Math.max(0, box.height / 2 - 4)
  const wander = (phase: number) => ry * Math.sin(phase * speed * down + index * 2.9)
  if (!flow) {
    const cx = box.x + box.width / 2
    const rx = Math.max(0, box.width / 2 - 10)
    return { at: (phase) => [cx + rx * Math.sin(phase * speed * across + index * 1.7), cy + wander(phase)], shift: () => 0 }
  }
  const lane = box.x + 8 + hash(index + 23) * Math.max(0, box.width - 16)
  const rx = Math.min(8, box.width / 6)
  return {
    at: (phase) => [lane + rx * Math.sin(phase * speed * across + index * 1.7) - flow * phase, cy + wander(phase)],
    shift: (phase) => flow * phase,
  }
}

export function track(path: Path, phase: number, joints: number): Joint[] {
  const offset = path.shift(phase)
  return spine(path.at, phase, joints).map((joint) => ({ ...joint, x: joint.x + offset }))
}

export function swayed(path: Path, phase: number, radii: readonly number[], seconds: number, rate: number, amount: number, index: number): Part[] {
  return track(path, phase, radii.length).map((joint, segment) => {
    const sway = Math.sin(seconds * rate - segment * 0.8 + index) * (segment / radii.length) * amount
    return { ...joint, x: joint.x + joint.normalX * sway, y: joint.y + joint.normalY * sway, radius: radii[segment] ?? 0.5 }
  })
}

const resting: Part = { x: 0, y: 0, normalX: 0, normalY: 1, radius: 0.5 }

export const segment = (parts: readonly Part[], index: number): Part => parts[Math.max(0, Math.min(parts.length - 1, index))] ?? resting

/** The unit vector from a segment toward the tail. */
export function backward(parts: readonly Part[], index: number): Point {
  const part = segment(parts, index)
  const next = parts[index + 1] ?? parts[index - 1] ?? part
  const sign = parts[index + 1] ? 1 : -1
  const length = Math.hypot(next.x - part.x, next.y - part.y) || 1
  return [((next.x - part.x) / length) * sign, ((next.y - part.y) / length) * sign]
}

/** Where a swimmer is and which way it faces, for bodies drawn whole rather than as a spine. */
export type Pose = { x: number; y: number; ax: number; ay: number }

export function pose(path: Path, travel: number): Pose {
  const [x0, y0] = path.at(travel - 0.05)
  const [x1, y1] = path.at(travel)
  const length = Math.hypot(x1 - x0, y1 - y0) || 1
  return { x: x1 + path.shift(travel), y: y1, ax: (x1 - x0) / length, ay: (y1 - y0) / length }
}

/** Points in a swimmer's own frame: `along` toward its nose, `side` to its right. */
export function facing({ x, y, ax, ay }: Pose): (along: number, side: number) => Point {
  return (along, side) => [x + ax * along - ay * side, y + ay * along + ax * side]
}

export function litDisc(canvas: Canvas, part: Part, color: number, tone: Tone): void {
  disc(canvas, part.x, part.y, part.radius, (_x, _y, _below, dx, dy) => {
    const lit = -(dx + dy) / (part.radius * 1.41)
    return tone(lit > 0.4 ? mix(color, 0xffffff, 0.14) : lit < -0.5 ? mix(color, 0x101418, 0.16) : color)
  })
}

/** Paints see-through pixels once each, so a fin's overlapping strokes do not build up into a solid patch. */
export function veil(canvas: Canvas): (x: number, y: number, color: number, alpha: number) => void {
  const seen = new Set<number>()
  return (x, y, color, alpha) => {
    const key = Math.floor(y) * 8192 + Math.floor(x)
    if (seen.has(key)) return
    seen.add(key)
    canvas.set(x, y, mix(canvas.get(x, y), color, alpha))
  }
}

export const sunk = (sink: Sink, x: number, y: number, deep: number): Tone => {
  const [tint, amount] = sink(x, y, deep)
  return (color) => mix(color, tint, amount)
}

type Member = { deep: number }

export function spined<M extends Member>(
  members: readonly M[],
  body: (member: M, phase: number, seconds: number, step: number) => Part[],
  paint: (canvas: Canvas, member: M, parts: Part[], seconds: number, tone: Tone) => void,
): Swimmers {
  let bodies: Part[][] = []
  return {
    update: (phase, seconds, step) => {
      bodies = members.map((member) => body(member, phase, seconds, step))
    },
    shadows: (canvas, shade) => {
      members.forEach((member, at) => {
        const parts = bodies[at] ?? []
        const head = segment(parts, 0)
        const [dx, dy] = shade.offset(head.x, head.y, member.deep)
        shadowOf(canvas, parts, dx, dy, shade.paint)
      })
    },
    draw: (canvas, seconds, sink, layer) => {
      if (layer !== "under") return
      members.forEach((member, at) => {
        const parts = bodies[at] ?? []
        const head = segment(parts, 0)
        paint(canvas, member, parts, seconds, sunk(sink, head.x, head.y, member.deep))
      })
    },
  }
}

/** `outline` gives the discs a swimmer's shadow is made of. */
export function posed<M extends Member, P extends Pose>(
  members: readonly M[],
  place: (member: M, phase: number, seconds: number, step: number) => P,
  outline: (at: (along: number, side: number) => Point, pose: P) => Round[],
  paint: (canvas: Canvas, member: M, pose: P, seconds: number, tone: Tone) => void,
): Swimmers {
  let poses: P[] = []
  return {
    update: (phase, seconds, step) => {
      poses = members.map((member) => place(member, phase, seconds, step))
    },
    shadows: (canvas, shade) => {
      members.forEach((member, at) => {
        const where = poses[at]
        if (!where) return
        const [dx, dy] = shade.offset(where.x, where.y, member.deep)
        shadowOf(canvas, outline(facing(where), where), dx, dy, shade.paint)
      })
    },
    draw: (canvas, seconds, sink, layer) => {
      if (layer !== "under") return
      members.forEach((member, at) => {
        const where = poses[at]
        if (where) paint(canvas, member, where, seconds, sunk(sink, where.x, where.y, member.deep))
      })
    },
  }
}

export function together(groups: readonly Swimmers[]): Swimmers {
  return {
    update: (phase, seconds, step) => {
      for (const group of groups) group.update(phase, seconds, step)
    },
    shadows: (canvas, shade) => {
      for (const group of groups) group.shadows(canvas, shade)
    },
    draw: (canvas, seconds, sink, layer, wet) => {
      for (const group of groups) group.draw(canvas, seconds, sink, layer, wet)
    },
  }
}

type Shoaler = { shoal: number; index: number; lag: number; side: number; kind: number }
export type Darter = Pose & { one: Shoaler }

export type ShoalShape = {
  shoals: number
  size: number
  pace: number
  /** How wide the school spreads across its leader's path. */
  spread: number
  /** How far behind the leader, in phase, the last fish trails. */
  lagSpan: number
  jitter: number
  deep: number
  trail: number
  paint: (canvas: Canvas, darter: Darter, seconds: number, tone: Tone) => void
}

export function shoal(box: Box, { flow, seed }: Stocking, shape: ShoalShape): Swimmers {
  const leaders = Array.from({ length: shape.shoals }, (_, at) => roamer(seed + at * 7 + 3, box, flow, shape.pace))
  const fish: Shoaler[] = []
  for (let at = 0; at < shape.shoals; at++) {
    for (let one = 0; one < shape.size; one++) {
      const index = seed * 31 + at * 17 + one
      fish.push({ shoal: at, index, lag: hash(index + 0.1) * shape.lagSpan, side: (hash(index + 0.2) - 0.5) * shape.spread, kind: hash(index + 0.3) })
    }
  }
  let darters: Darter[] = []
  return {
    update: (phase, seconds) => {
      darters = fish.flatMap((one) => {
        const leader = leaders[one.shoal]
        if (!leader) return []
        const [x0, y0] = leader.at(phase - one.lag - 0.04)
        const [x1, y1] = leader.at(phase - one.lag)
        const length = Math.hypot(x1 - x0, y1 - y0) || 1
        const ax = (x1 - x0) / length
        const ay = (y1 - y0) / length
        const side = one.side + Math.sin(seconds * shape.jitter + one.index) * 0.8
        const surge = Math.sin(seconds * shape.jitter * 0.6 + one.index * 1.9) * 0.7
        return [{ one, ax, ay, x: x1 + leader.shift(phase) - ay * side + ax * surge, y: y1 + ax * side + ay * surge }]
      })
    },
    shadows: (canvas, shade) => {
      for (const darter of darters) {
        const [dx, dy] = shade.offset(darter.x, darter.y, shape.deep)
        for (let step = 0; step < shape.trail; step++) {
          const x = darter.x - darter.ax * step + dx
          const y = darter.y - darter.ay * step + dy
          canvas.set(x, y, shade.paint(x, y, canvas.get(x, y)))
        }
      }
    },
    draw: (canvas, seconds, sink, layer) => {
      if (layer !== "under") return
      for (const darter of darters) shape.paint(canvas, darter, seconds, sunk(sink, darter.x, darter.y, shape.deep))
    },
  }
}
