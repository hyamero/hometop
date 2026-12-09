import { mix } from "../../core/color.ts"
import type { Canvas } from "../canvas.ts"
import { type Box, type Darter, type Species, type Stocking, type Swimmers, shoal, type Tone } from "../swimmers.ts"

function drawMedaka(canvas: Canvas, { x, y, ax, ay, one }: Darter, seconds: number, tone: Tone): void {
  const gold = one.kind > 0.65
  const flash = Math.sin(seconds * 0.8 + one.shoal * 2 - one.index * 0.05) > 0.985
  const body = gold ? 0xf0963c : 0xa9b6aa
  canvas.set(x, y, tone(flash ? 0xffffff : gold ? 0xffc463 : 0xdce4d6))
  canvas.set(x - ax, y - ay, tone(body))
  canvas.set(x - ax * 2, y - ay * 2, mix(canvas.get(x - ax * 2, y - ay * 2), tone(body), 0.45))
}

export function medakaShoals(box: Box, stocking: Stocking, shoals: number): Swimmers {
  return shoal(box, { ...stocking, seed: stocking.seed + 20 }, {
    shoals,
    size: stocking.big ? 12 : 9,
    pace: 1.6,
    spread: 9,
    lagSpan: 3.2,
    jitter: 1.3,
    deep: 0.1,
    trail: 2,
    paint: drawMedaka,
  })
}

export const medaka: Species = { create: (box, stocking) => medakaShoals(box, stocking, stocking.big ? 2 : 1) }
