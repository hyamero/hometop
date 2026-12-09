import { mix } from "../core/color.ts"
import type { Canvas } from "./canvas.ts"
import type { Mood } from "./mood.ts"
import { disc, hash, stepper } from "./paint.ts"
import type { Scene } from "./scenes.ts"

const shallow = 0x23707a
const deep = 0x0a2c38
const glint = 0xa8e6df
const padGreen = 0x3f8c3c
const padRim = 0x2a672c
const padLight = 0x5aa84f
const petal = 0xf6b7c9
const pollen = 0xfff0a0
const firefly = 0xfff6a8

type Pattern = { base: number; spots: Record<number, number>; fin: number }

const patterns: Pattern[] = [
  { base: 0xf5f0e6, spots: { 1: 0xe24a30, 2: 0xe24a30, 5: 0xe24a30, 6: 0xe24a30 }, fin: 0xdcd6cc },
  { base: 0xf39a2b, spots: { 0: 0xf8b850, 1: 0xf6a83a }, fin: 0xf2b46a },
  { base: 0x2a2a30, spots: { 1: 0xf2efe8, 3: 0xd9442e, 4: 0xd9442e, 7: 0xf2efe8 }, fin: 0x55555e },
  { base: 0xf2cf55, spots: { 0: 0xf6dd86 }, fin: 0xe8d58e },
]

const radii = [1.9, 2.4, 2.6, 2.5, 2.2, 1.8, 1.4, 1.0, 0.7, 0.5]

function drawWater(canvas: Canvas, seconds: number): void {
  const { width, height } = canvas
  const across = Array.from({ length: width }, (_, x) => [Math.sin(x * 0.31), Math.cos(x * 0.31), Math.sin(x * 0.12), Math.cos(x * 0.12)] as const)
  for (let y = 0; y < height; y++) {
    const base = mix(shallow, deep, height > 1 ? y / (height - 1) : 0)
    const soft = mix(base, glint, 0.08)
    const bright = mix(base, glint, 0.18)
    const first = seconds * 0.55 + Math.sin(y * 0.23 + seconds * 0.3) * 1.8
    const second = y * 0.47 - seconds * 0.4
    const [sinFirst, cosFirst, sinSecond, cosSecond] = [Math.sin(first), Math.cos(first), Math.sin(second), Math.cos(second)]
    for (let x = 0; x < width; x++) {
      const [sinA, cosA, sinB, cosB] = across[x] ?? [0, 1, 0, 1]
      const wave = sinA * cosFirst + cosA * sinFirst + sinB * cosSecond + cosB * sinSecond
      canvas.set(x, y, wave > 1.4 ? bright : wave > 1.05 ? soft : base)
    }
  }
}

type Pad = { x: number; y: number; radius: number; notch: number; flower: boolean }

function pads(canvas: Canvas, seconds: number): Pad[] {
  const count = Math.max(2, Math.min(14, Math.round((canvas.width * canvas.height) / 600)))
  return Array.from({ length: count }, (_, index) => ({
    x: hash(index * 3 + 1) * canvas.width + Math.sin(seconds * 0.12 + index) * 0.8,
    y: hash(index * 3 + 2) * canvas.height,
    radius: 2.5 + hash(index * 3 + 3) * 3.5,
    notch: hash(index * 7 + 5) * Math.PI * 2,
    flower: index % 3 === 1,
  }))
}

function drawPad(canvas: Canvas, pad: Pad): void {
  disc(canvas, pad.x + 1, pad.y + 1, pad.radius, (_x, _y, color) => mix(color, deep, 0.45))
  disc(canvas, pad.x, pad.y, pad.radius, (x, y, color) => {
    const dx = x + 0.5 - pad.x
    const dy = y + 0.5 - pad.y
    const turn = Math.abs(((Math.atan2(dy, dx) - pad.notch + Math.PI * 3) % (Math.PI * 2)) - Math.PI)
    if (turn < 0.35 && Math.hypot(dx, dy) > 0.6) return color
    if (Math.hypot(dx, dy) > pad.radius - 1) return padRim
    return dx + dy < -pad.radius * 0.4 ? padLight : padGreen
  })
  if (!pad.flower) return
  disc(canvas, pad.x - 0.5, pad.y - 0.5, 1.4, () => petal)
  canvas.set(pad.x - 0.5, pad.y - 0.5, pollen)
}

type Fish = { pattern: Pattern; at: (phase: number) => [number, number] }

function school(canvas: Canvas): Fish[] {
  const count = canvas.width * canvas.height > 3000 ? 4 : 2
  const { width, height } = canvas
  return Array.from({ length: count }, (_, index) => {
    const speed = 0.09 + hash(index + 11) * 0.05
    const across = 1 + (index % 2) * 0.5
    const down = 1.3 + (index % 3) * 0.4
    return {
      pattern: patterns[index % patterns.length] ?? patterns[0] ?? { base: 0xffffff, spots: {}, fin: 0xffffff },
      at: (phase: number) => [
        width / 2 + Math.max(0, width / 2 - 12) * Math.sin(phase * speed * across + index * 1.7),
        height / 2 + Math.max(0, height / 2 - 5) * Math.sin(phase * speed * down + index * 2.9),
      ],
    }
  })
}

function drawFish(canvas: Canvas, fish: Fish, phase: number, seconds: number): void {
  const [headX, headY] = fish.at(phase)
  const [backX, backY] = fish.at(phase - 0.02)
  const pace = Math.max(0.01, Math.hypot(headX - backX, headY - backY) / 0.02)
  const gap = Math.min(3, 1.1 / pace)
  const body = radii.map((radius, segment) => {
    const [x, y] = fish.at(phase - segment * gap)
    const [nextX, nextY] = fish.at(phase - (segment + 1) * gap)
    const length = Math.hypot(x - nextX, y - nextY) || 1
    const sway = Math.sin(seconds * 6 - segment * 0.8) * (segment / radii.length) * 0.8
    return { x: x + (-(y - nextY) / length) * sway, y: y + ((x - nextX) / length) * sway, radius }
  })
  for (const part of body) disc(canvas, part.x + 2, part.y + 3, part.radius, (_x, _y, color) => mix(color, deep, 0.3))
  const fin = (segment: number, reach: number, back: number, spread: number) => {
    const part = body[segment]
    const next = body[segment + 1] ?? body[segment - 1]
    if (!part || !next) return
    const sign = body[segment + 1] ? 1 : -1
    const length = Math.hypot(next.x - part.x, next.y - part.y) || 1
    const alongX = ((next.x - part.x) / length) * sign
    const alongY = ((next.y - part.y) / length) * sign
    for (const side of [-1, 1]) {
      for (let step = 0; step <= reach; step += 0.5) {
        const out = spread * side * (step / reach) + (side === 1 ? flick : -flick) * (step / reach)
        canvas.set(part.x + alongX * (back + step) - alongY * out, part.y + alongY * (back + step) + alongX * out, fish.pattern.fin)
      }
    }
  }
  const flick = Math.sin(seconds * 6) * 0.7
  fin(radii.length - 1, 2.5, 0.5, 2.2)
  fin(2, 2, 0, 3.4)
  for (let segment = body.length - 1; segment >= 0; segment--) {
    const part = body[segment]
    if (part) disc(canvas, part.x, part.y, part.radius, () => fish.pattern.spots[segment] ?? fish.pattern.base)
  }
}

function drawFireflies(canvas: Canvas, seconds: number, mood: Mood): void {
  const dark = Math.max(0, (0.6 - mood.daylight) / 0.6)
  if (dark <= 0) return
  for (let index = 0; index < 7; index++) {
    const blink = Math.max(0, Math.sin(seconds * 1.7 + index * 2.3)) * dark
    if (blink < 0.15) continue
    const x = hash(index + 50) * canvas.width + Math.sin(seconds * 0.35 + index * 2) * 5
    const y = hash(index + 80) * canvas.height + Math.cos(seconds * 0.28 + index) * 3
    canvas.light(x, y, mix(0x1a2a20, firefly, blink))
    canvas.light(x + 1, y, mix(0x1a2a20, firefly, blink * 0.45))
    canvas.light(x, y - 1, mix(0x1a2a20, firefly, blink * 0.45))
  }
}

export function createKoi(): Scene {
  const tick = stepper()
  let phase = 0
  return {
    id: "koi",
    name: "Koi pond",
    surface: "water",
    draw: (canvas, seconds, mood) => {
      phase += tick(seconds) * (0.45 + 0.55 * mood.daylight) * 0.6
      drawWater(canvas, seconds)
      for (const fish of school(canvas)) drawFish(canvas, fish, phase, seconds)
      for (const pad of pads(canvas, seconds)) drawPad(canvas, pad)
      drawFireflies(canvas, seconds, mood)
    },
  }
}
