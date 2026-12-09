import { mix } from "../../core/color.ts"
import type { Canvas } from "../canvas.ts"
import { disc, hash } from "../paint.ts"
import { backward, type Part, roamer, type Species, segment, spined, swayed, type Tone } from "../swimmers.ts"

type Look = { base: number; edge: number; spot: number; barbel: number; fin: number; eye: number }

const dark: Look = { base: 0x353c44, edge: 0x58616a, spot: 0x22272d, barbel: 0x8a7e66, fin: 0x444c55, eye: 0x0e0e10 }
const albino: Look = { base: 0xeccfae, edge: 0xf8e2c8, spot: 0xdcb08e, barbel: 0xf6d8c0, fin: 0xe8c4a2, eye: 0xc8445a }

const radii = [2.0, 2.3, 2.2, 2.0, 1.8, 1.6, 1.4, 1.2, 1.0, 0.8, 0.6, 0.45]

type Catfish = { index: number; look: Look; deep: number; path: ReturnType<typeof roamer> }

function drawCatfish(canvas: Canvas, fish: Catfish, parts: Part[], seconds: number, tone: Tone): void {
  const { look } = fish
  const blend = (x: number, y: number) => canvas.set(x, y, mix(canvas.get(x, y), tone(look.fin), 0.8))
  const last = segment(parts, parts.length - 1)
  const [bx, by] = backward(parts, parts.length - 1)
  for (const lobe of [-1, 1]) {
    const angle = Math.atan2(by, bx) + lobe * 0.55
    for (let reach = 0.5; reach <= 2.5; reach += 0.5) blend(last.x + Math.cos(angle) * reach, last.y + Math.sin(angle) * reach)
  }
  const chest = segment(parts, 2)
  const [ax, ay] = backward(parts, 2)
  for (const side of [-1, 1]) {
    for (let step = 0.5; step <= 2.5; step += 0.5) {
      const out = chest.radius + step * 0.8
      blend(chest.x - ay * side * out + ax * step * 0.9, chest.y + ax * side * out + ay * step * 0.9)
    }
  }
  for (let at = parts.length - 1; at >= 0; at--) {
    const part = segment(parts, at)
    const spotted = hash(at + fish.index * 13) > 0.55
    disc(canvas, part.x, part.y, part.radius, (_x, _y, _below, dx, dy) => {
      const reach = Math.hypot(dx, dy) / part.radius
      const lit = -(dx + dy) / (part.radius * 1.41)
      let color = reach > 0.72 ? look.edge : spotted && reach < 0.45 ? look.spot : look.base
      if (lit > 0.45) color = mix(color, 0xffffff, 0.1)
      if (lit < -0.5) color = mix(color, 0x000000, 0.18)
      return tone(color)
    })
  }
  const head = segment(parts, 0)
  const [hx, hy] = backward(parts, 0)
  const forward = Math.atan2(-hy, -hx)
  disc(canvas, head.x - hx * 0.9, head.y - hy * 0.9, 1.7, () => tone(look.base))
  for (const side of [-1, 1]) {
    let x = head.x - hx * 1.6 - hy * side * 1.2
    let y = head.y - hy * 1.6 + hx * side * 1.2
    for (let reach = 0; reach < 6; reach += 0.5) {
      const angle = forward + side * (0.5 + reach * 0.32) + Math.sin(seconds * 1.8 + fish.index + side + reach * 0.4) * 0.12
      x += Math.cos(angle) * 0.5
      y += Math.sin(angle) * 0.5
      canvas.set(x, y, mix(canvas.get(x, y), tone(look.barbel), 0.85))
    }
    const short = forward + side * 0.3
    for (let reach = 0.5; reach <= 2; reach += 0.5) canvas.set(head.x - hx * 2.4 + Math.cos(short) * reach, head.y - hy * 2.4 + Math.sin(short) * reach, tone(look.barbel))
    canvas.set(head.x - hx * 1.2 - hy * side * 1.3, head.y - hy * 1.2 + hx * side * 1.3, tone(look.eye))
  }
}

/** A small pond keeps only the albino: the dark one vanishes against the bottom at that size. */
export const catfish: Species = {
  create: (box, { big, flow, seed, count }) => {
    const looks = big ? [dark, albino] : [albino]
    const members = looks.slice(0, count ?? looks.length).map((look, at): Catfish => {
      const index = seed + 60 + at * 3
      return { index, look, deep: look === dark ? 0.6 : 0.35, path: roamer(index, box, flow, 0.45) }
    })
    return spined(members, (fish, phase, seconds) => swayed(fish.path, phase, radii, seconds, 3.2, 0.9, fish.index), drawCatfish)
  },
}
