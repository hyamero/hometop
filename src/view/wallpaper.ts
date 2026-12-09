import { drawShader, type Frame, type Rect, text } from "tui"
import type { State } from "../state.ts"
import { type Canvas, createCanvas, grade, rain } from "../wallpaper/canvas.ts"
import { easeMood, type Mood, moodName, targetMood } from "../wallpaper/mood.ts"
import { findScene } from "../wallpaper/scenes.ts"
import { drawBoxFrame } from "./frame.ts"
import type { Inks } from "./palette.ts"

export const wallpaperMinRows = 5

let animating = false
let canvas: Canvas | null = null
let mood: Mood | null = null
let moodAt = 0
let startedAt: number | null = null

export const wallpaperShown = () => animating

export function setWallpaperAnimating(on: boolean): void {
  animating = on
}

export const wantsWallpaper = (state: State) => findScene(state.config.wallpaper.scene) !== null

/** Returns whether the wallpaper should keep moving. A frozen one repaints its last picture without asking the scene. */
export function drawWallpaper(frame: Frame, rect: Rect, state: State, look: Inks, frozen: boolean): boolean {
  const scene = findScene(state.config.wallpaper.scene)
  if (!scene) return false
  const date = new Date(state.now)
  const target = targetMood(state.config.wallpaper.mood, date)
  mood = mood ? easeMood(mood, target, state.now - moodAt) : target
  moodAt = state.now
  const right = moodName(state.config.wallpaper.mood, mood, date.getHours())
  const inner = drawBoxFrame(frame, rect, { name: scene.name.toLowerCase(), right }, look)
  if (inner.columns <= 0 || inner.rows <= 0) return false
  const fits = canvas !== null && canvas.width === inner.columns && canvas.height === inner.rows * 2
  if (frozen && fits && canvas) {
    const { pixels, width } = canvas
    drawShader(frame, inner, (x, y) => pixels[y * width + x] ?? 0)
    return false
  }
  if (!canvas || !fits) canvas = createCanvas(inner.columns, inner.rows * 2)
  startedAt ??= state.now
  const seconds = (state.now - startedAt) / 1000
  scene.draw(canvas, seconds, mood)
  const failure = "failure" in scene && typeof scene.failure === "string" ? scene.failure : null
  if (failure) {
    text(frame, inner.x, inner.y, failure, look.faint, inner)
    return false
  }
  grade(canvas, mood)
  rain(canvas, seconds, mood, scene.surface === "water")
  const { pixels, width } = canvas
  drawShader(frame, inner, (x, y) => pixels[y * width + x] ?? 0)
  return !frozen
}
