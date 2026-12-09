import { mix } from "../core/color.ts"
import type { Canvas } from "./canvas.ts"
import { disc, ellipse, hash, spine, stepper } from "./paint.ts"
import type { Scene } from "./scenes.ts"

const shallow = 0x3a5e46
const deep = 0x223b30
const silt = 0x4d5a3c
const pebbles = [0x6c7466, 0x837a66, 0x5a6360, 0x8c8673]
const leaf = 0x4f8f45
const leafDark = 0x356b33
const duckweed = 0x9acb5c

type Morph = { skin: number; edge: number; gill: number; gillTip: number; eye: number }

const morphs: Morph[] = [
  { skin: 0xf4b3c2, edge: 0xe597aa, gill: 0xd9527a, gillTip: 0xf27c99, eye: 0x1b1b1f },
  { skin: 0xf0d48a, edge: 0xdcbb6c, gill: 0xe0866a, gillTip: 0xf2a585, eye: 0xc0475a },
]

const radii = [2.4, 2.6, 2.1, 1.8, 1.9, 1.9, 1.7, 1.4, 1.1, 0.9, 0.7, 0.5, 0.4]
const frontLegs = 3
const backLegs = 6

function drawFloor(canvas: Canvas, seconds: number): void {
  const { width, height } = canvas
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const murk = Math.sin(x * 0.07 + Math.sin(y * 0.11) * 2) + Math.sin(y * 0.09 - x * 0.03)
      const base = mix(shallow, deep, 0.5 + murk * 0.25)
      const caustic = Math.sin(x * 0.42 + seconds * 0.5 + Math.sin(y * 0.3 + seconds * 0.25) * 2) + Math.sin(y * 0.5 - seconds * 0.35)
      canvas.set(x, y, hash(x * 31 + y * 17) > 0.96 ? mix(base, silt, 0.6) : caustic > 1.5 ? mix(base, 0x9fd0a4, 0.1) : base)
    }
  }
  const stones = Math.max(2, Math.round((width * height) / 260))
  for (let index = 0; index < stones; index++) {
    const x = hash(index * 5 + 2) * width
    const y = hash(index * 5 + 3) * height
    const color = mix(pebbles[index % pebbles.length] ?? silt, deep, 0.25)
    ellipse(canvas, x, y, 1.2 + hash(index) * 1.6, 0.9 + hash(index + 1) * 1.1, () => color)
    canvas.set(x - 0.5, y - 0.5, mix(color, 0xffffff, 0.18))
  }
}

function drawWeeds(canvas: Canvas, seconds: number): void {
  const clumps = Math.max(2, Math.round((canvas.width * canvas.height) / 900))
  for (let index = 0; index < clumps; index++) {
    const cx = hash(index * 7 + 11) * canvas.width
    const cy = hash(index * 7 + 12) * canvas.height
    const fronds = 6 + Math.floor(hash(index * 7 + 13) * 4)
    for (let frond = 0; frond < fronds; frond++) {
      const angle = (frond / fronds) * Math.PI * 2 + hash(index + frond) * 0.5 + Math.sin(seconds * 0.6 + index + frond) * 0.12
      const reach = 3 + hash(index * 13 + frond) * 3.5
      for (let step = 0; step <= reach; step += 0.7) {
        const x = cx + Math.cos(angle) * step
        const y = cy + Math.sin(angle) * step
        canvas.set(x, y, step > reach - 1.2 ? leaf : leafDark)
        if (step > 1 && Math.round(step * 2) % 3 === 0) canvas.set(x - Math.sin(angle), y + Math.cos(angle), leaf)
      }
    }
  }
}

function drawDuckweed(canvas: Canvas, seconds: number): void {
  const count = Math.max(3, Math.round((canvas.width * canvas.height) / 220))
  for (let index = 0; index < count; index++) {
    const x = (hash(index + 70) * canvas.width + seconds * (0.4 + hash(index + 71) * 0.4)) % Math.max(1, canvas.width)
    const y = hash(index + 72) * canvas.height + Math.sin(seconds * 0.3 + index) * 0.6
    canvas.set(x, y, duckweed)
    if (index % 3 === 0) canvas.set(x + 1, y, mix(duckweed, leaf, 0.4))
  }
}

type Swimmer = { morph: Morph; at: (phase: number) => readonly [number, number] }

function swimmers(canvas: Canvas): Swimmer[] {
  const count = canvas.width * canvas.height > 2500 ? 2 : 1
  const { width, height } = canvas
  return Array.from({ length: count }, (_, index) => ({
    morph: morphs[index % morphs.length] ?? morphs[0] ?? { skin: 0xffffff, edge: 0xffffff, gill: 0xffffff, gillTip: 0xffffff, eye: 0 },
    at: (phase: number) =>
      [
        width / 2 + Math.max(0, width / 2 - 14) * Math.sin(phase * (0.05 + index * 0.017) + index * 2.2),
        height / 2 + Math.max(0, height / 2 - 6) * Math.sin(phase * (0.073 + index * 0.011) + index * 0.9),
      ] as const,
  }))
}

function drawSwimmer(canvas: Canvas, swimmer: Swimmer, phase: number, seconds: number, index: number): void {
  const { morph } = swimmer
  const body = spine(swimmer.at, phase, radii.length).map((joint, segment) => {
    const sway = Math.sin(seconds * 2.2 + index - segment * 0.55) * (segment / radii.length) * 1.1
    return { ...joint, x: joint.x + joint.normalX * sway, y: joint.y + joint.normalY * sway, radius: radii[segment] ?? 0.4 }
  })
  for (const part of body) disc(canvas, part.x + 1.5, part.y + 2, part.radius, (_x, _y, color) => mix(color, deep, 0.35))
  const stride = Math.sin(seconds * 3 + index * 2)
  for (const [segment, swing] of [
    [frontLegs, stride],
    [backLegs, -stride],
  ] as const) {
    const part = body[segment]
    const next = body[segment + 1]
    if (!part || !next) continue
    const alongX = next.x - part.x
    const alongY = next.y - part.y
    for (const side of [-1, 1]) {
      for (let step = 1; step <= 3; step++) {
        const out = part.radius + step * 0.8
        canvas.set(part.x + part.normalX * out * side + alongX * swing * side * step * 0.35, part.y + part.normalY * out * side + alongY * swing * side * step * 0.35, morph.edge)
      }
    }
  }
  for (let segment = body.length - 1; segment >= 0; segment--) {
    const part = body[segment]
    if (!part) continue
    const finned = segment >= 6
    if (finned) disc(canvas, part.x, part.y, part.radius + 0.9, (_x, _y, color) => mix(color, morph.skin, 0.4))
    disc(canvas, part.x, part.y, part.radius, () => (segment === 0 ? morph.skin : mix(morph.skin, morph.edge, segment / radii.length)))
  }
  const head = body[0]
  const neck = body[1]
  if (!head || !neck) return
  const backX = neck.x - head.x
  const backY = neck.y - head.y
  for (const side of [-1, 1]) {
    for (let stalk = 0; stalk < 3; stalk++) {
      const flutter = Math.sin(seconds * 2.5 + stalk + side) * 0.3
      const spread = 1.2 + stalk * 0.9
      for (let step = 1; step <= 3; step++) {
        const x = neck.x + head.normalX * side * (neck.radius + step * 0.9) + backX * (spread * step * 0.25 + flutter)
        const y = neck.y + head.normalY * side * (neck.radius + step * 0.9) + backY * (spread * step * 0.25 + flutter)
        canvas.set(x, y, step === 3 ? morph.gillTip : morph.gill)
      }
    }
    canvas.set(head.x - backX * 0.6 + head.normalX * side * 1.4, head.y - backY * 0.6 + head.normalY * side * 1.4, morph.eye)
  }
}

export function createAxolotl(): Scene {
  const tick = stepper()
  let phase = 0
  return {
    id: "axolotl",
    name: "Axolotl pond",
    surface: "water",
    draw: (canvas, seconds, mood) => {
      const amble = 0.35 + 0.65 * Math.max(0, Math.sin(seconds * 0.21))
      phase += tick(seconds) * amble * (0.6 + 0.4 * mood.daylight) * 0.5
      drawFloor(canvas, seconds)
      drawWeeds(canvas, seconds)
      swimmers(canvas).forEach((swimmer, index) => drawSwimmer(canvas, swimmer, phase, seconds, index))
      drawDuckweed(canvas, seconds)
    },
  }
}
