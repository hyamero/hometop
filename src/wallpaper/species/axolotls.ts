import { mix } from "../../core/color.ts"
import type { Canvas } from "../canvas.ts"
import { disc, hash, pick } from "../paint.ts"
import { type Part, roamer, type Species, segment, spined, swayed, type Tone } from "../swimmers.ts"

type Morph = { skin: number; edge: number; gill: number; gillTip: number; eye: number }

const morphs: [Morph, ...Morph[]] = [
  { skin: 0xf4b3c2, edge: 0xe597aa, gill: 0xd9527a, gillTip: 0xf27c99, eye: 0x1b1b1f },
  { skin: 0xf0d48a, edge: 0xdcbb6c, gill: 0xe0866a, gillTip: 0xf2a585, eye: 0xc0475a },
  { skin: 0x4c5038, edge: 0x3c402c, gill: 0x5a4a3c, gillTip: 0x7a6450, eye: 0xd8c050 },
  { skin: 0x26262e, edge: 0x1e1e26, gill: 0x3a2e4a, gillTip: 0x5a4a72, eye: 0x0a0a0e },
]

const radii = [2.4, 2.6, 2.1, 1.8, 1.9, 1.9, 1.7, 1.4, 1.1, 0.9, 0.7, 0.5, 0.4]
const frontLegs = 3
const backLegs = 6
const finFrom = 6

type Axolotl = { index: number; morph: Morph; deep: number; travel: number; path: ReturnType<typeof roamer> }

function drawAxolotl(canvas: Canvas, lotl: Axolotl, body: Part[], seconds: number, tone: Tone): void {
  const { morph } = lotl
  const stride = Math.sin(seconds * 3 + lotl.index * 2)
  for (const [at, swing] of [[frontLegs, stride], [backLegs, -stride]] as const) {
    const part = segment(body, at)
    const next = segment(body, at + 1)
    const alongX = next.x - part.x
    const alongY = next.y - part.y
    for (const side of [-1, 1]) {
      for (let step = 1; step <= 3; step++) {
        const out = part.radius + step * 0.8
        canvas.set(part.x + part.normalX * out * side + alongX * swing * side * step * 0.35, part.y + part.normalY * out * side + alongY * swing * side * step * 0.35, tone(morph.edge))
      }
    }
  }
  for (let at = body.length - 1; at >= 0; at--) {
    const part = segment(body, at)
    if (at >= finFrom) disc(canvas, part.x, part.y, part.radius + 0.9, (_x, _y, color) => mix(color, tone(morph.skin), 0.4))
    disc(canvas, part.x, part.y, part.radius, () => tone(at === 0 ? morph.skin : mix(morph.skin, morph.edge, at / radii.length)))
  }
  const head = segment(body, 0)
  const neck = segment(body, 1)
  const backX = neck.x - head.x
  const backY = neck.y - head.y
  for (const side of [-1, 1]) {
    for (let stalk = 0; stalk < 3; stalk++) {
      const flutter = Math.sin(seconds * 2.5 + stalk + side) * 0.3
      const spread = 1.2 + stalk * 0.9
      for (let step = 1; step <= 3; step++) {
        const x = neck.x + head.normalX * side * (neck.radius + step * 0.9) + backX * (spread * step * 0.25 + flutter)
        const y = neck.y + head.normalY * side * (neck.radius + step * 0.9) + backY * (spread * step * 0.25 + flutter)
        canvas.set(x, y, tone(step === 3 ? morph.gillTip : morph.gill))
      }
    }
    canvas.set(head.x - backX * 0.6 + head.normalX * side * 1.4, head.y - backY * 0.6 + head.normalY * side * 1.4, tone(morph.eye))
  }
}

/** Each axolotl walks in its own slow surges instead of at the pond's pace. */
export const axolotls: Species = {
  create: (box, { big, flow, seed, count }) => {
    const members = Array.from({ length: count ?? (big ? 3 : 2) }, (_, at): Axolotl => {
      const index = seed + 70 + at
      return { index, morph: pick(morphs, at), deep: 0.35, travel: hash(index) * 30, path: roamer(index, box, flow, 0.55) }
    })
    return spined(members, (lotl, _phase, seconds, step) => {
      lotl.travel += step * (0.35 + 0.65 * Math.max(0, Math.sin(seconds * 0.21 + lotl.index)))
      return swayed(lotl.path, lotl.travel, radii, seconds, 2.2, 1.1, lotl.index)
    }, drawAxolotl)
  },
}
