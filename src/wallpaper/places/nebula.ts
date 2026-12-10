import { mix } from "../../core/color.ts"
import type { Canvas } from "../canvas.ts"
import { band, clamp01, fbm, hash, noise, smoothstep } from "../paint.ts"
import type { Scene } from "../scenes.ts"
import { createTouches } from "../touches.ts"

const LIT = 0x1000000
const space = [0x05071a, 0x080b22, 0x0b0e2a] as const
const gas = [0x0b0e2a, 0x161437, 0x261a4d, 0x3d1f63, 0x5e2673, 0x8a347f, 0xbb5486, 0xe58a8c, 0xfac7a8] as const
const coolGas = [0x0b0e2a, 0x0f1d3c, 0x14324f, 0x1b4d62, 0x2a6f78] as const
const starTints = [0xffffff, 0xcfe0ff, 0xfff0d0, 0xffd7c2] as const
/** Pixels the gas pans across, there and back, over `panSeconds`. */
const pan = 24
const panSeconds = 1800
const flareSeconds = 1.6
const meteorEvery = 23
const meteorSeconds = 0.7

type Star = { x: number; y: number; tint: number; rate: number; phase: number; big: boolean }
type Layout = { width: number; height: number; sky: Uint32Array; stars: Star[] }

function plan(width: number, height: number): Layout {
  const wide = width + pan
  const sky = new Uint32Array(wide * height)
  const scale = 1 / Math.max(28, Math.min(wide, height * 2.4) * 0.38)
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < wide; x++) {
      const u = x * scale
      const v = y * scale * 1.9
      const warpX = fbm(u * 0.7 + 3.1, v * 0.7, 5) - 0.5
      const warpY = fbm(u * 0.7, v * 0.7 + 8.4, 6) - 0.5
      const river = clamp01(1 - Math.abs(y / height - 0.5 - (x / wide - 0.5) * 0.5 - warpY * 0.9) * 2.4)
      const body = fbm(u + warpX * 2.4, v + warpY * 2.4, 7)
      const strands = 1 - Math.abs(fbm(u * 2.6 + warpX * 4, v * 2.6 + warpY * 4, 9) - 0.5) * 2
      const fine = noise(u * 7 + warpY * 3, v * 7, 17)
      const dust = smoothstep((fbm(u * 2.1 + warpY * 3, v * 2.1, 11) - 0.56) * 6)
      const warm = clamp01((body * river * 1.5 - 0.22) * 1.9 * (0.55 + strands ** 3 * 0.8) + (fine - 0.5) * 0.12) * (1 - dust * 0.9)
      const cool = clamp01((fbm(u * 0.9 + 9, v * 0.9 + warpX * 2, 13) - 0.45) * 1.8 * (0.6 + strands * 0.5)) * (1 - warm * 1.6) * (1 - dust * 0.6)
      let color = band(space, noise(u * 3, v * 3, 2), x, y, 1)
      if (cool > 0.05) color = band(coolGas, cool, x, y, 1.2)
      if (warm > 0.05) color = band(gas, warm, x, y, 1.2)
      if (hash(x * 0.731 + y * 17.13) > 0.992) color = mix(color, 0x9aa4c8, 0.35 + hash(x + y * 3.1) * 0.4)
      sky[y * wide + x] = color | LIT
    }
  }
  const stars = Array.from({ length: Math.max(3, Math.round((width * height) / 160)) }, (_, index): Star => ({
    x: Math.floor(hash(index + 0.11) * width),
    y: Math.floor(hash(index + 0.37) * height),
    tint: starTints[Math.floor(hash(index + 0.53) * starTints.length)] ?? 0xffffff,
    rate: 0.4 + hash(index + 0.71) * 1.6,
    phase: hash(index + 0.89) * Math.PI * 2,
    big: hash(index + 0.97) > 0.93,
  }))
  return { width, height, sky, stars }
}

/** Stars only step between a few brightnesses, so most frames leave most of them where they were. */
const twinkle = (star: Star, seconds: number) => Math.round((0.55 + 0.45 * Math.sin(seconds * star.rate + star.phase)) * 3) / 3

function drawStar(canvas: Canvas, star: Star, seconds: number): void {
  const glow = twinkle(star, seconds)
  const under = canvas.get(star.x, star.y)
  canvas.light(star.x, star.y, mix(under, star.tint, 0.35 + glow * 0.65))
  if (!star.big) return
  const arm = mix(under, star.tint, glow * 0.45)
  for (const [dx, dy] of [[1, 0], [-1, 0], [0, 1], [0, -1]] as const) canvas.light(star.x + dx, star.y + dy, mix(canvas.get(star.x + dx, star.y + dy), arm, 0.8))
}

function drawFlare(canvas: Canvas, x: number, y: number, age: number): void {
  const life = 1 - age / flareSeconds
  const reach = 2 + smoothstep(age / 0.35) * 6
  const core = smoothstep(life * 1.4)
  for (let step = -Math.ceil(reach); step <= Math.ceil(reach); step++) {
    const fade = core * (1 - Math.abs(step) / (reach + 1)) ** 1.5
    canvas.light(x + step, y, mix(canvas.get(x + step, y), 0xfff4e6, fade))
    canvas.light(x, y + step * 0.5, mix(canvas.get(x, y + step * 0.5), 0xfff4e6, fade))
  }
  const ring = 1.5 + (age / flareSeconds) * 9
  for (let step = 0; step < 28; step++) {
    const angle = (step / 28) * Math.PI * 2
    const px = x + Math.cos(angle) * ring
    const py = y + Math.sin(angle) * ring * 0.5
    canvas.light(px, py, mix(canvas.get(px, py), 0xf6b9a4, life * 0.6))
  }
}

function drawMeteor(canvas: Canvas, seconds: number): void {
  const round = Math.floor(seconds / meteorEvery)
  const age = seconds - round * meteorEvery - hash(round + 0.3) * (meteorEvery - meteorSeconds)
  if (age < 0 || age > meteorSeconds) return
  const share = age / meteorSeconds
  const startX = hash(round + 0.5) * canvas.width * 0.7 + canvas.width * 0.2
  const startY = hash(round + 0.7) * canvas.height * 0.4
  const length = Math.max(8, canvas.width * 0.18)
  const headX = startX - share * length
  const headY = startY + share * length * 0.35
  for (let trail = 0; trail < 7; trail++) {
    const fade = (1 - trail / 7) * (1 - share * 0.5)
    const px = headX + trail * 1.2
    const py = headY - trail * 0.42
    canvas.light(px, py, mix(canvas.get(px, py), 0xffffff, fade))
  }
}

/** Gas worked out once per size, panning a pixel at a time, under twinkling stars. A click flares a star. */
export function createNebula(): Scene {
  let layout: Layout | null = null
  const flares = createTouches(flareSeconds)
  return {
    id: "nebula",
    name: "Nebula",
    touch: (x, y) => flares.add(x, y),
    busy: () => flares.busy,
    draw: (canvas, seconds) => {
      if (!layout || layout.width !== canvas.width || layout.height !== canvas.height) layout = plan(canvas.width, canvas.height)
      const { width, height, sky } = layout
      const wide = width + pan
      const offset = Math.round(((1 - Math.cos((seconds / panSeconds) * Math.PI * 2)) / 2) * pan)
      for (let y = 0; y < height; y++) canvas.pixels.set(sky.subarray(y * wide + offset, y * wide + offset + width), y * width)
      for (const star of layout.stars) drawStar(canvas, star, seconds)
      drawMeteor(canvas, seconds)
      for (const flare of flares.at(seconds)) drawFlare(canvas, flare.x, flare.y, flare.age)
    },
  }
}
