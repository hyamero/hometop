import { drawShader, type Frame, type Rect, text } from "tui"
import type { State } from "../state.ts"
import { type Canvas, createCanvas, grade, rain } from "../wallpaper/canvas.ts"
import { easeMood, type Mood, moodName, targetMood } from "../wallpaper/mood.ts"
import { findScene } from "../wallpaper/scenes.ts"
import { drawBoxFrame } from "./frame.ts"
import type { Inks } from "./palette.ts"

export const wallpaperMinRows = 5

let shown = false
let canvas: Canvas | null = null
let mood: Mood | null = null
let moodAt = 0
let startedAt: number | null = null

export const wallpaperShown = () => shown

/** Each frame starts, and a frame under the menu ends, with nothing to animate. */
export function beginWallpaper(): void {
  shown = false
}

export const wantsWallpaper = (state: State) => findScene(state.config.wallpaper.scene) !== null

export function drawWallpaper(frame: Frame, rect: Rect, state: State, look: Inks): void {
  const scene = findScene(state.config.wallpaper.scene)
  if (!scene) return
  const date = new Date(state.now)
  const target = targetMood(state.config.wallpaper.mood, date)
  mood = mood ? easeMood(mood, target, state.now - moodAt) : target
  moodAt = state.now
  const right = moodName(state.config.wallpaper.mood, mood, date.getHours())
  const inner = drawBoxFrame(frame, rect, { name: scene.name.toLowerCase(), right }, look)
  if (inner.columns <= 0 || inner.rows <= 0) return
  if (!canvas || canvas.width !== inner.columns || canvas.height !== inner.rows * 2) canvas = createCanvas(inner.columns, inner.rows * 2)
  startedAt ??= state.now
  const seconds = (state.now - startedAt) / 1000
  scene.draw(canvas, seconds, mood)
  const failure = "failure" in scene && typeof scene.failure === "string" ? scene.failure : null
  if (failure) {
    text(frame, inner.x, inner.y, failure, look.faint, inner)
    return
  }
  grade(canvas, mood)
  rain(canvas, seconds, mood, scene.surface === "water")
  const { pixels, width } = canvas
  drawShader(frame, inner, (x, y) => pixels[y * width + x] ?? 0)
  shown = true
}
