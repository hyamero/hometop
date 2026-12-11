import { mix } from "../core/color.ts"
import type { Mood } from "./mood.ts"
import { hash } from "./paint.ts"

/** Pixels a wallpaper paints, `0xrrggbb`, row by row. Built-in scenes and wallpaper scripts share it. */
export type Canvas = {
  width: number
  height: number
  pixels: Uint32Array
  get(x: number, y: number): number
  set(x: number, y: number, color: number): void
  /** A pixel that gives off its own light, such as a firefly: night and rain leave it as it is. */
  light(x: number, y: number, color: number): void
  fill(color: number): void
}

const LIT = 0x1000000
const COLOR = 0xffffff

export function createCanvas(width: number, height: number): Canvas {
  const pixels = new Uint32Array(width * height)
  const index = (x: number, y: number) => {
    const column = Math.floor(x)
    const row = Math.floor(y)
    return column < 0 || row < 0 || column >= width || row >= height ? -1 : row * width + column
  }
  return {
    width,
    height,
    pixels,
    get: (x, y) => {
      const at = index(x, y)
      return at < 0 ? 0 : (pixels[at] ?? 0) & COLOR
    },
    set: (x, y, color) => {
      const at = index(x, y)
      if (at >= 0) pixels[at] = color & COLOR
    },
    light: (x, y, color) => {
      const at = index(x, y)
      if (at >= 0) pixels[at] = (color & COLOR) | LIT
    },
    fill: (color) => pixels.fill(color & COLOR),
  }
}

const night = { red: 0.28, green: 0.36, blue: 0.62, lift: 6 }
const warm = { red: 46, green: 14, blue: -26 }

function gradeChannel(value: number, nightScale: number, daylight: number, lift: number): number {
  return value * (nightScale + (1 - nightScale) * daylight) + lift * (1 - daylight)
}

export function grade(canvas: Canvas, mood: Mood): void {
  const { daylight, rain, warmth } = mood
  if (daylight >= 1 && rain <= 0 && warmth <= 0) {
    for (let at = 0; at < canvas.pixels.length; at++) canvas.pixels[at] = (canvas.pixels[at] ?? 0) & COLOR
    return
  }
  const grey = rain * 0.45
  const dim = 1 - rain * 0.22
  for (let at = 0; at < canvas.pixels.length; at++) {
    const pixel = canvas.pixels[at] ?? 0
    if (pixel & LIT) {
      canvas.pixels[at] = pixel & COLOR
      continue
    }
    let red = gradeChannel((pixel >> 16) & 255, night.red, daylight, night.lift)
    let green = gradeChannel((pixel >> 8) & 255, night.green, daylight, night.lift)
    let blue = gradeChannel(pixel & 255, night.blue, daylight, night.lift * 2)
    const luma = red * 0.3 + green * 0.59 + blue * 0.11
    red = (red + (luma - red) * grey) * dim + warm.red * warmth
    green = (green + (luma - green) * grey) * dim + warm.green * warmth
    blue = (blue + (luma - blue) * grey) * dim + warm.blue * warmth
    const clamp = (value: number) => Math.max(0, Math.min(255, Math.round(value)))
    canvas.pixels[at] = (clamp(red) << 16) | (clamp(green) << 8) | clamp(blue)
  }
}

const rippleSeconds = 1.2

/** Streaks over everything, and rings where drops land on water. Runs after `grade`. */
export function rain(canvas: Canvas, seconds: number, mood: Mood, wet: ((x: number, y: number) => boolean) | null): void {
  if (mood.rain <= 0.01) return
  const { width, height } = canvas
  const streak = mix(0x5f6f80, 0xc8d8e4, mood.daylight)
  const drops = Math.round(((width * height) / 90) * mood.rain)
  for (let index = 0; index < drops; index++) {
    const speed = 38 + hash(index) * 20
    const fall = height + 8
    const y = ((seconds * speed + hash(index + 0.7) * fall) % fall) - 4
    const x = hash(index + 0.5) * (width + 10) - y * 0.25
    for (let trail = 0; trail < 3; trail++) {
      const px = x + trail * 0.25
      const py = y - trail
      canvas.set(px, py, mix(canvas.get(px, py), streak, (0.5 - trail * 0.15) * mood.rain))
    }
  }
  if (!wet) return
  const rings = Math.max(1, Math.round(((width * height) / 400) * mood.rain))
  for (let index = 0; index < rings; index++) {
    const clock = seconds + hash(index + 3) * rippleSeconds
    const cycle = Math.floor(clock / rippleSeconds)
    const age = (clock % rippleSeconds) / rippleSeconds
    const cx = hash(index * 13 + cycle * 7.3) * width
    const cy = hash(index * 17 + cycle * 3.1) * height
    const radius = 0.5 + age * 3.5
    const steps = Math.round(8 + radius * 6)
    for (let step = 0; step < steps; step++) {
      const angle = (step / steps) * Math.PI * 2
      const px = cx + Math.cos(angle) * radius
      const py = cy + Math.sin(angle) * radius * 0.8
      if (wet(Math.floor(px), Math.floor(py))) canvas.set(px, py, mix(canvas.get(px, py), streak, (1 - age) * 0.55 * mood.rain))
    }
  }
}

/** Runs after `grade`, in place of `rain` for scenes that snow. */
export function snow(canvas: Canvas, seconds: number, mood: Mood): void {
  if (mood.rain <= 0.01) return
  const { width, height } = canvas
  const flake = mix(0x9aa8c0, 0xf6f9ff, mood.daylight)
  const flakes = Math.round(((width * height) / 70) * mood.rain)
  for (let index = 0; index < flakes; index++) {
    const speed = 3 + hash(index) * 5
    const fall = height + 4
    const y = ((seconds * speed + hash(index + 0.7) * fall) % fall) - 2
    const x = hash(index + 0.5) * width + Math.sin(seconds * 0.9 + index) * 1.6
    canvas.set(x, y, mix(canvas.get(x, y), flake, 0.85 * mood.rain))
    if (hash(index + 0.3) > 0.8) canvas.set(x + 1, y, mix(canvas.get(x + 1, y), flake, 0.45 * mood.rain))
  }
}
