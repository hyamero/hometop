import { mix } from "../../core/color.ts"
import type { Canvas } from "../canvas.ts"
import { disc, hash, pick } from "../paint.ts"
import { backward, type Part, roamer, type Species, segment, spined, swayed, type Tone } from "../swimmers.ts"

type Pattern = { base: number; spots: Record<number, number>; fin: number }

const patterns: [Pattern, ...Pattern[]] = [
  { base: 0xf5f0e6, spots: { 1: 0xe24a30, 2: 0xe24a30, 5: 0xe24a30, 6: 0xe24a30 }, fin: 0xdcd6cc },
  { base: 0xf39a2b, spots: { 0: 0xf8b850, 1: 0xf6a83a }, fin: 0xf2b46a },
  { base: 0xf5f0e6, spots: { 0: 0xd8402c, 3: 0xd8402c, 4: 0xd8402c, 7: 0xd8402c }, fin: 0xe2dcd2 },
  { base: 0x2a2a30, spots: { 1: 0xf2efe8, 3: 0xd9442e, 4: 0xd9442e, 7: 0xf2efe8 }, fin: 0x55555e },
  { base: 0xf2cf55, spots: { 0: 0xf6dd86 }, fin: 0xe8d58e },
]

const radii = [1.9, 2.4, 2.6, 2.5, 2.2, 1.8, 1.4, 1.0, 0.7, 0.5]

type Koi = { index: number; pattern: Pattern; deep: number; path: ReturnType<typeof roamer> }

function drawKoi(canvas: Canvas, fish: Koi, parts: Part[], seconds: number, tone: Tone): void {
  const flick = Math.sin(seconds * 6 + fish.index) * 0.7
  const fin = (at: number, reach: number, back: number, spread: number) => {
    const part = segment(parts, at)
    const [alongX, alongY] = backward(parts, at)
    for (const side of [-1, 1]) {
      for (let step = 0; step <= reach; step += 0.5) {
        const out = spread * side * (step / reach) + flick * side * (step / reach)
        const x = part.x + alongX * (back + step) - alongY * out
        const y = part.y + alongY * (back + step) + alongX * out
        canvas.set(x, y, mix(canvas.get(x, y), tone(fish.pattern.fin), 0.75))
      }
    }
  }
  fin(radii.length - 1, 2.5, 0.5, 2.2)
  fin(2, 2, 0, 3.4)
  for (let at = parts.length - 1; at >= 0; at--) {
    const part = segment(parts, at)
    const color = fish.pattern.spots[at] ?? fish.pattern.base
    disc(canvas, part.x, part.y, part.radius, (_x, _y, _below, dx, dy) => {
      const lit = -(dx + dy) / (part.radius * 1.41)
      return tone(lit > 0.4 ? mix(color, 0xffffff, 0.14) : lit < -0.5 ? mix(color, 0x101418, 0.16) : color)
    })
  }
}

export const koi: Species = {
  create: (box, { big, flow, seed, count }) => {
    const members = Array.from({ length: count ?? (big ? 5 : 3) }, (_, at): Koi => {
      const index = at + seed
      return { index, pattern: pick(patterns, index), deep: at === 2 ? 0.9 : hash(index + 40) * 0.2, path: roamer(index, box, flow, 1) }
    })
    return spined(members, (fish, phase, seconds) => swayed(fish.path, phase, radii, seconds, 6, 0.8, fish.index), drawKoi)
  },
}
