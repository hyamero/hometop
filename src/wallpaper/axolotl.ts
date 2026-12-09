import { mix } from "../core/color.ts"
import type { Canvas } from "./canvas.ts"
import { ellipse, hash, stepper } from "./paint.ts"
import type { Scene } from "./scenes.ts"

const surfaceWater = 0x2f5e52
const floorWater = 0x17352d
const ray = 0x8fd0b0
const sand = 0x7a6748
const deepSand = 0x54452f
const grain = 0x938060
const pebbles = [0x6f736f, 0x8a8174, 0x5b5f63]
const weeds = [0x3f7d3a, 0x56974a]
const skin = 0xf3a6b5
const belly = 0xf9c8d0
const gill = 0xd94f73
const gillTip = 0xf27c99
const eye = 0x1b1b1f
const bubble = 0xcdeee5

const floorAt = (canvas: Canvas, x: number) => canvas.height * 0.82 + Math.sin(x * 0.09) * 1.5 + Math.sin(x * 0.23 + 1) * 0.8

function drawWater(canvas: Canvas, seconds: number): void {
  const { width, height } = canvas
  const drift = Math.sin(seconds * 0.2) * 0.5
  for (let y = 0; y < height; y++) {
    const depth = height > 1 ? y / (height - 1) : 0
    const base = mix(surfaceWater, floorWater, depth)
    for (let x = 0; x < width; x++) {
      const beam = Math.max(0, Math.sin((x + y * 0.6) * 0.08 + drift)) ** 8 * (1 - depth) * 0.14
      canvas.set(x, y, mix(base, ray, beam))
    }
  }
}

function drawFloor(canvas: Canvas): void {
  const { width, height } = canvas
  for (let x = 0; x < width; x++) {
    const top = Math.floor(floorAt(canvas, x))
    for (let y = Math.max(0, top); y < height; y++) {
      const speck = hash(x * 31 + y * 17) > 0.93
      canvas.set(x, y, speck ? grain : mix(sand, deepSand, (y - top) / Math.max(1, height - top)))
    }
  }
  const count = Math.max(1, Math.floor(width / 14))
  for (let index = 0; index < count; index++) {
    const x = hash(index * 5 + 2) * width
    const y = floorAt(canvas, x) + 1 + hash(index * 5 + 3) * 2
    const color = pebbles[index % pebbles.length] ?? sand
    ellipse(canvas, x, y, 1.6 + hash(index) * 1.4, 1 + hash(index + 1) * 0.6, () => color)
    canvas.set(x - 1, y - 1, mix(color, 0xffffff, 0.25))
  }
}

function drawWeeds(canvas: Canvas, seconds: number): void {
  const count = Math.max(2, Math.floor(canvas.width / 18))
  for (let index = 0; index < count; index++) {
    const baseX = hash(index * 7 + 1) * canvas.width
    const tall = canvas.height * (0.35 + hash(index * 7 + 2) * 0.4)
    const ground = floorAt(canvas, baseX)
    for (let step = 0; step < tall; step++) {
      const lean = (step / tall) ** 1.3
      const x = baseX + Math.sin(seconds * 0.9 + index + step * 0.18) * lean * 2.5
      const color = weeds[Math.floor(step / 2) % 2] ?? weeds[0] ?? 0
      canvas.set(x, ground - step, color)
      if (step % 4 === 2) canvas.set(x + (index % 2 === 0 ? 1 : -1), ground - step, color)
    }
  }
}

function drawAxolotl(canvas: Canvas, x: number, y: number, facing: number, seconds: number, index: number): void {
  const at = (dx: number, dy: number, color: number) => canvas.set(x + dx * facing, y + dy, color)
  for (let step = 0; step <= 9; step++) {
    const wave = Math.sin(seconds * 3 - step * 0.6 + index) * 0.7 * (step / 9)
    const thick = 1.3 * (1 - step / 9) + 0.3
    const fin = 0.8 + Math.sin((step / 9) * Math.PI) * 1.2
    for (let dy = -thick - fin; dy <= thick + fin; dy += 0.5) {
      const inFin = Math.abs(dy) > thick
      const behind = canvas.get(x + (-5 - step) * facing, y + dy + wave)
      at(-5 - step, dy + wave, inFin ? mix(behind, skin, 0.45) : skin)
    }
  }
  const stride = Math.sin(seconds * 2 + index) > 0 ? 1 : 0
  for (const legX of [-2, -6]) {
    at(legX + stride, 2, mix(skin, gill, 0.3))
    at(legX + stride, 3, mix(skin, gill, 0.3))
  }
  ellipse(canvas, x - 4.5 * facing, y + 0.3, 4.8, 1.9, (_px, py) => (py + 0.5 > y + 0.8 ? belly : skin))
  ellipse(canvas, x, y - 0.2, 3.3, 2.7, (_px, py) => (py + 0.5 > y + 1.4 ? belly : skin))
  for (let stalk = 0; stalk < 3; stalk++) {
    const sway = Math.sin(seconds * 1.4 + stalk + index) * 0.4
    for (const side of [-1, 1]) {
      at(-1.5 - stalk * 1.2, side * 2.6, gill)
      at(-2.2 - stalk * 1.2 + sway, side * 3.5, gill)
      at(-2.9 - stalk * 1.2 + sway, side * 4.3, gillTip)
    }
  }
  at(1.5, -0.9, eye)
  at(2, 1.1, mix(skin, gill, 0.5))
  at(1, 1.3, mix(skin, gill, 0.5))
}

function drawBubbles(canvas: Canvas, seconds: number): void {
  const count = Math.max(1, Math.floor(canvas.width / 10))
  for (let index = 0; index < count; index++) {
    const rise = 2 + hash(index + 40) * 3
    const y = canvas.height - ((seconds * rise + hash(index + 5) * canvas.height) % (canvas.height + 2))
    const x = hash(index + 60) * canvas.width + Math.sin(seconds * 1.3 + index) * 0.7
    canvas.set(x, y, mix(canvas.get(x, y), bubble, 0.6))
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
      phase += tick(seconds) * (0.6 + 0.4 * mood.daylight)
      drawWater(canvas, seconds)
      drawWeeds(canvas, seconds)
      drawFloor(canvas)
      const count = canvas.width * canvas.height > 2500 ? 2 : 1
      for (let index = 0; index < count; index++) {
        const turn = phase * 0.05 + index * 2.4
        const x = canvas.width * (0.5 + 0.38 * Math.sin(turn))
        const y = canvas.height * (0.5 + 0.16 * Math.sin(phase * 0.083 + index * 1.3))
        drawAxolotl(canvas, x, y, Math.cos(turn) >= 0 ? 1 : -1, seconds, index)
      }
      drawBubbles(canvas, seconds)
    },
  }
}
