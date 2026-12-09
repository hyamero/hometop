import { mix } from "../../core/color.ts"
import type { Canvas } from "../canvas.ts"
import type { Mood } from "../mood.ts"
import { band, disc, fbm, hash, pick } from "../paint.ts"
import type { Layout, Place } from "../pond.ts"
import { drawFireflies, drawStone, type Stone } from "../scenery.ts"

type Bush = { x: number; y: number; r: number; seed: number }
type ZenLayout = Layout & {
  inPond(x: number, y: number): boolean
  rocks: Stone[]
  steps: Stone[]
  bushes: Bush[]
  spout: { x0: number; x1: number; y: number }
  base: Uint32Array
}

const water = [0x05121a, 0x081a22, 0x0c242c, 0x112e36, 0x173840] as const
const gravel = [0x9c968a, 0xb4aea0, 0xcac4b6, 0xdcd8cc] as const
const coping: [number, ...number[]] = [0x7a7a76, 0x8e8c86, 0xa2a09a]
const planks: [number, ...number[]] = [0x6a4a30, 0x7a5638, 0x8a6442]
const stoneTones = [0x26241f, 0x3e3a33, 0x5e574c, 0x857b6c, 0xaca290] as const
const stepTones = [0x4a4844, 0x66625c, 0x84807a, 0xa29e96, 0xbcb8b0] as const
const leaves = [0x1a3418, 0x284a22, 0x3a6430, 0x528040] as const
const copingWidth = 2.2
const copingBlocks = 36
/** Rake lines circle each rock and the pond this far out, then run straight. */
const ringReach = 7

function plan(width: number, height: number): ZenLayout {
  const pond = { x: width * 0.6, y: height * 0.45, a: width * 0.28, b: height * 0.33 }
  const metric = (x: number, y: number, grow: number) => (Math.abs(x + 0.5 - pond.x) / (pond.a + grow)) ** 4 + (Math.abs(y + 0.5 - pond.y) / (pond.b + grow)) ** 4
  const inPond = (x: number, y: number) => metric(x, y, 0) < 1
  const onCoping = (x: number, y: number) => !inPond(x, y) && metric(x, y, copingWidth) < 1
  const deckTop = height - 4
  const rocks: Stone[] = [
    { x: width * 0.14, y: height * 0.3, rx: 4.2, ry: 2.8, seed: 131 },
    { x: width * 0.24, y: height * 0.62, rx: 2.6, ry: 1.8, seed: 132 },
    { x: width * 0.08, y: height * 0.68, rx: 1.8, ry: 1.3, seed: 133 },
  ]
  const steps = [0.26, 0.34, 0.42].map((share, index): Stone => ({ x: width * share + index, y: height - 7 - index * 1.5, rx: 2.4, ry: 1.3, seed: 140 + index }))
  const ringDistance = (x: number, y: number) => {
    let nearest = Number.POSITIVE_INFINITY
    for (const rock of rocks) nearest = Math.min(nearest, (Math.hypot((x + 0.5 - rock.x) / rock.rx, (y + 0.5 - rock.y) / rock.ry) - 1) * Math.min(rock.rx, rock.ry) * 1.6)
    const pondReach = (metric(x, y, copingWidth) ** 0.25 - 1) * Math.min(pond.a, pond.b)
    return Math.min(nearest, pondReach * 1.3)
  }
  const base = new Uint32Array(width * height)
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const at = y * width + x
      if (inPond(x, y)) {
        const inner = 1 - metric(x, y, 0)
        const shaded = metric(x - 1.2, y - 1.6, 0) >= 1
        base[at] = mix(band(water, Math.min(1, inner * 2.2) * 0.8 + (fbm(x * 0.05, y * 0.12, 134) - 0.5) * 0.25, x, y, 0.8), 0x000000, shaded ? 0.4 : 0)
      } else if (onCoping(x, y)) {
        const turn = (Math.atan2((y + 0.5 - pond.y) / pond.b, (x + 0.5 - pond.x) / pond.a) + Math.PI) / (Math.PI * 2)
        const block = Math.floor(turn * copingBlocks)
        const seam = Math.abs(turn * copingBlocks - block - 0.5) > 0.42
        const lit = -(x - pond.x) / pond.a - (y - pond.y) / pond.b
        base[at] = seam ? 0x4a4a46 : mix(pick(coping, hash(block + 3) * coping.length), lit > 0 ? 0xdcdad4 : 0x2a2a28, Math.min(0.35, Math.abs(lit) * 0.25))
      } else if (y >= deckTop) {
        const stagger = (y % 2) * 5
        const seam = (x + stagger) % 11 === 0
        base[at] = y === deckTop ? 0xa07a52 : seam ? 0x4a3420 : pick(planks, y + Math.floor((x + stagger) / 11))
      } else {
        const reach = ringDistance(x, y)
        const ridge = reach < ringReach ? Math.floor(reach) % 2 === 0 : y % 2 === 0
        base[at] = band(gravel, (ridge ? 0.72 : 0.3) + (hash(x * 3.1 + y * 7.3) - 0.5) * 0.12, x, y, 0.4)
      }
    }
  }
  const bushes: Bush[] = [
    { x: width - 3, y: height - 6, r: 7, seed: 150 },
    { x: width * 0.36, y: 1, r: 4.5, seed: 151 },
    { x: 2, y: height * 0.1, r: 5, seed: 152 },
  ]
  const spout = { x0: pond.x - pond.a - 9, x1: pond.x - pond.a + 3, y: Math.round(pond.y - pond.b * 0.45) }
  const box = { x: pond.x - pond.a + 3, y: pond.y - pond.b + 2, width: pond.a * 2 - 6, height: pond.b * 2 - 4 }
  return { width, height, inPond, rocks, steps, bushes, spout, base, box }
}

function under(canvas: Canvas, seconds: number, _mood: Mood, layout: ZenLayout): void {
  canvas.pixels.set(layout.base)
  for (let y = 0; y < canvas.height; y++) {
    for (let x = 0; x < canvas.width; x++) {
      const twinkle = hash(x * 7.13 + y * 13.7)
      if (twinkle > 0.993 && layout.inPond(x, y) && Math.sin(seconds * 1.6 + twinkle * 900) > 0.55) canvas.set(x, y, mix(canvas.get(x, y), 0x9fd0d8, 0.35))
    }
  }
}

const dripSeconds = 2.4

function surface(canvas: Canvas, seconds: number, _mood: Mood, layout: ZenLayout): void {
  const cx = layout.spout.x1 + 1.5
  const cy = layout.spout.y + 1.5
  for (let ring = 0; ring < 3; ring++) {
    const age = (seconds / dripSeconds + ring / 3) % 1
    const radius = 1 + age * 9
    const steps = Math.round(10 + radius * 6)
    for (let step = 0; step < steps; step++) {
      const angle = (step / steps) * Math.PI * 2
      const x = cx + Math.cos(angle) * radius
      const y = cy + Math.sin(angle) * radius * 0.7
      if (layout.inPond(x, y)) canvas.set(x, y, mix(canvas.get(x, y), 0xc8e8ec, 0.4 * (1 - age)))
    }
  }
  const splash = Math.floor(seconds * 8)
  for (let drop = 0; drop < 3; drop++) canvas.set(cx + (hash(drop + splash) - 0.5) * 2, cy + (hash(drop + 0.5 + splash) - 0.5) * 1.5, 0xe8f6fa)
}

function drawSpout(canvas: Canvas, { x0, x1, y }: ZenLayout["spout"]): void {
  for (let x = x0; x <= x1; x++) {
    canvas.set(x + 1, y + 2, mix(canvas.get(x + 1, y + 2), 0x000000, 0.4))
    canvas.set(x + 1, y + 3, mix(canvas.get(x + 1, y + 3), 0x000000, 0.3))
  }
  for (let x = x0; x <= x1; x++) {
    const node = Math.round(x - x0) % 6 === 5
    canvas.set(x, y, node ? 0x6a8a32 : 0xa8d062)
    canvas.set(x, y + 1, node ? 0x3e5a1e : 0x6e9a36)
  }
  canvas.set(x1 + 1, y + 1, 0xcde8f0)
}

function drawBush(canvas: Canvas, bush: Bush): void {
  disc(canvas, bush.x + 2, bush.y + 3, bush.r, (_x, _y, color) => mix(color, 0x000000, 0.35))
  disc(canvas, bush.x, bush.y, bush.r, (x, y, _color, dx, dy) => {
    const lit = -(dx + dy) / (bush.r * 1.41)
    if (hash(x * 3.7 + y * 5.1 + bush.seed) > 0.86 && lit > -0.2) return hash(x + y * 2) > 0.5 ? 0xf07aa8 : 0xe8508a
    return band(leaves, 0.45 + lit * 0.45 + (fbm(x * 0.6, y * 0.9, bush.seed) - 0.5) * 0.5, x, y, 1)
  })
}

function top(canvas: Canvas, seconds: number, mood: Mood, layout: ZenLayout): void {
  for (const rock of layout.rocks) {
    for (let step = 0; step < 40; step++) {
      const angle = (step / 40) * Math.PI * 2
      canvas.set(rock.x + Math.cos(angle) * (rock.rx + 0.8), rock.y + Math.sin(angle) * (rock.ry + 0.8), step % 3 ? 0x3e6a2a : 0x5a8a3a)
    }
    drawStone(canvas, rock, stoneTones, { moss: [0x3b6a2a, 0x5a8f38], shadow: (_x, _y, color) => mix(color, 0x000000, 0.3) })
  }
  for (const step of layout.steps) drawStone(canvas, step, stepTones, { shadow: (_x, _y, color) => mix(color, 0x000000, 0.25) })
  drawSpout(canvas, layout.spout)
  for (const bush of layout.bushes) drawBush(canvas, bush)
  drawFireflies(canvas, seconds, mood)
}

export const zen: Place<ZenLayout> = {
  id: "zen",
  name: "Raked courtyard",
  fish: "axolotls",
  plan,
  under,
  offset: (_layout, _x, _y, deep) => [1 + deep * 2, 2 + deep * 2],
  shadow: (layout, x, y, color) => (layout.inPond(x, y) ? mix(color, 0x000000, 0.45) : color),
  sink: (_layout, _x, _y, deep) => [0x0a1c22, 0.05 + deep * 0.45],
  wet: (layout, x, y) => layout.inPond(x, y),
  surface,
  top,
}
