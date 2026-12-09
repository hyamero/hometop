import { mix } from "../../core/color.ts"
import type { Canvas } from "../canvas.ts"
import { hash, pick } from "../paint.ts"
import { backward, litDisc, type Part, roamer, type Species, segment, spined, swayed, type Tone, veil } from "../swimmers.ts"

type Pattern = { base: number; spots: Record<number, number>; fin: number; eye: number; bulge?: boolean }

const patterns: [Pattern, ...Pattern[]] = [
  { base: 0xf25a26, spots: { 0: 0xf68a3c }, fin: 0xffa274, eye: 0x1a120c },
  { base: 0xf1ede6, spots: { 0: 0xe8402a }, fin: 0xf0e6de, eye: 0x2a2020 },
  { base: 0xe9e6f0, spots: { 0: 0x2c2c40, 2: 0xf08a3c, 3: 0x3c3c62 }, fin: 0xb8bce0, eye: 0x101018 },
  { base: 0x24222a, spots: { 0: 0x34303c }, fin: 0x4a4656, eye: 0x5a5668, bulge: true },
  { base: 0xf6bf3a, spots: {}, fin: 0xf8d98a, eye: 0x2a1a0a },
]

const radii = [1.8, 2.4, 2.6, 2.4, 1.9, 1.2]

type Goldfish = { index: number; pattern: Pattern; deep: number; path: ReturnType<typeof roamer> }

function drawGoldfish(canvas: Canvas, fish: Goldfish, parts: Part[], seconds: number, tone: Tone): void {
  const { pattern } = fish
  const fan = veil(canvas)
  const last = segment(parts, parts.length - 1)
  const [bx, by] = backward(parts, parts.length - 1)
  const back = Math.atan2(by, bx)
  for (let reach = 5.5; reach >= 0.5; reach -= 0.5) {
    const spread = 0.14 + reach * 0.085
    const sweep = Math.sin(seconds * 3.5 + fish.index * 1.3 - reach * 0.5) * 0.06 * reach
    for (let turn = -spread; turn <= spread + 0.01; turn += 0.5 / reach) {
      const notch = reach > 3.8 && Math.abs(turn) < 0.14
      if (notch) continue
      const angle = back + turn + sweep
      const edge = reach > 4.9 || Math.abs(turn) > spread - 0.5 / reach
      fan(last.x + Math.cos(angle) * reach, last.y + Math.sin(angle) * reach, tone(edge ? mix(pattern.fin, 0xffffff, 0.35) : pattern.fin), edge ? 0.85 : 0.65)
    }
  }
  const chest = segment(parts, 1)
  const [ax, ay] = backward(parts, 1)
  const flap = Math.sin(seconds * 5 + fish.index) * 0.5
  for (const side of [-1, 1]) {
    for (let step = 0.5; step <= 1.5; step += 0.5) {
      const out = chest.radius + step
      const along = step * 0.8 + flap * side * 0.5
      fan(chest.x - ay * side * out + ax * along, chest.y + ax * side * out + ay * along, tone(pattern.fin), 0.6)
    }
  }
  for (let at = parts.length - 1; at >= 0; at--) litDisc(canvas, segment(parts, at), pattern.spots[at] ?? pattern.base, tone)
  const nose = segment(parts, 0)
  const [hx, hy] = backward(parts, 0)
  const bulge = pattern.bulge ? 1.9 : 1.1
  for (const side of [-1, 1]) canvas.set(nose.x - hx * 0.6 - hy * side * bulge, nose.y - hy * 0.6 + hx * side * bulge, tone(pattern.eye))
}

export const goldfish: Species = {
  create: (box, { big, flow, seed, count }) => {
    const members = Array.from({ length: count ?? (big ? 5 : 3) }, (_, at): Goldfish => {
      const index = at + seed + 10
      return { index, pattern: pick(patterns, index), deep: at === 1 ? 0.7 : hash(index + 40) * 0.2, path: roamer(index, box, flow, 0.75) }
    })
    return spined(members, (fish, phase, seconds) => swayed(fish.path, phase, radii, seconds, 4.5, 0.6, fish.index), drawGoldfish)
  },
}
