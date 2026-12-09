import { mix } from "../../core/color.ts"
import type { Canvas } from "../canvas.ts"
import { blob, disc, line, pick } from "../paint.ts"
import { facing, type Point, type Pose, pose, posed, roamer, type Species, type Tone } from "../swimmers.ts"

type Look = { shell: readonly [number, number, number, number]; rim: number; mark: number; skin: number; stripe: number; ear: number | null }

const looks: [Look, ...Look[]] = [
  { shell: [0x3a4a22, 0x56682e, 0x728a3a, 0x94aa4c], rim: 0x26301a, mark: 0xd8c850, skin: 0x5e7440, stripe: 0xe0d060, ear: 0xd8402e },
  { shell: [0x3a342a, 0x585040, 0x786c54, 0x9a8c6c], rim: 0x2a241c, mark: 0xc8b47a, skin: 0x6a6854, stripe: 0xd0c890, ear: null },
]

type Turtle = { index: number; look: Look; deep: number; path: ReturnType<typeof roamer> }

function drawTurtle(canvas: Canvas, turtle: Turtle, where: Pose, seconds: number, tone: Tone): void {
  const { x, y, ax, ay } = where
  const { look } = turtle
  const at = facing(where)
  const stroke = Math.sin(seconds * 2.2 + turtle.index * 2)
  for (const side of [-1, 1]) {
    const sweep = stroke * side
    line(canvas, ...at(1.5, side * 1.8), ...at(2.6 + sweep * 1.1, side * 4.4), tone(look.skin))
    line(canvas, ...at(-1.8, side * 1.6), ...at(-3.6 + sweep * 0.8, side * 3.5), tone(look.skin))
  }
  const reach = 4.4 + Math.sin(seconds * 0.5 + turtle.index) * 0.4
  const [hx, hy] = at(reach, 0)
  disc(canvas, hx, hy, 1.4, () => tone(look.skin))
  canvas.set(...at(reach - 0.3, 0), tone(look.stripe))
  for (const side of [-1, 1]) {
    canvas.set(...at(reach + 0.5, side * 0.75), tone(0x14140c))
    if (look.ear !== null) canvas.set(...at(reach - 0.9, side * 1.05), tone(look.ear))
  }
  canvas.set(...at(-4.4, 0), tone(look.skin))
  blob(canvas, x, y, 4, 3.1, Math.atan2(ay, ax), (px, py, _below, along, across) => {
    const lit = -(px + 0.5 - x + (py + 0.5 - y)) / 4
    if (along * along + across * across > 0.76) {
      const scute = Math.floor((Math.atan2(across, along) + Math.PI) * 1.6) % 2
      return tone(scute ? look.rim : mix(look.rim, look.mark, 0.45))
    }
    if (Math.abs(across) < 0.16) return tone(mix(look.shell[2], look.shell[3], 0.6))
    return tone(look.shell[lit > 0.45 ? 3 : lit > -0.1 ? 2 : lit > -0.55 ? 1 : 0])
  })
}

const round = ([x, y]: Point, radius: number) => ({ x, y, radius })

export const turtles: Species = {
  create: (box, { big, flow, seed, count }) => {
    const members = Array.from({ length: count ?? (big ? 2 : 1) }, (_, at): Turtle => {
      const index = seed + 30 + at * 5
      return { index, look: pick(looks, at), deep: 0.25, path: roamer(index, box, flow, 0.4) }
    })
    return posed(
      members,
      (turtle, phase) => pose(turtle.path, phase),
      (at) => [round(at(0, 0), 3.2), round(at(1.3, 0), 2.9), round(at(-1.3, 0), 2.9), round(at(4.4, 0), 1.4)],
      drawTurtle,
    )
  },
}
