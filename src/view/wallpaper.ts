import { drawShader, type Frame, type Rect, text } from "tui"
import { stepMood } from "../menu.ts"
import { nextFish, nextScene, type State } from "../state.ts"
import { type Canvas, createCanvas, grade, rain, snow } from "../wallpaper/canvas.ts"
import { easeMood, type Mood, moodName, targetMood } from "../wallpaper/mood.ts"
import { createRipples, type Ripples } from "../wallpaper/ripples.ts"
import { findScene, type Scene, shownFish, wallpaperScene } from "../wallpaper/scenes.ts"
import { createSteady, type Steady } from "../wallpaper/steady.ts"
import { onClick } from "./clicks.ts"
import { boxInner, drawBoxFrame } from "./frame.ts"
import type { Inks } from "./palette.ts"

export const wallpaperMinRows = 5

let animating = false
let canvas: Canvas | null = null
let steady: Steady = createSteady()
let shown = new Uint32Array(0)
let mood: Mood | null = null
let moodAt = 0
let startedAt: number | null = null
let ripples: Ripples | null = null
let ripplesFor: Scene | null = null
let shored = false
let rippledAt = 0
let pointerAt: { x: number; y: number } | null = null
let showing: Scene | null = null

export const wallpaperShown = () => animating
/** True while a ripple or a click on the scene is still playing out. */
export const wallpaperBusy = () => (ripples?.moving ?? false) || (showing?.busy?.() ?? false)
export const wallpaperFps = () => showing?.fps ?? fps.calm

const fps = { calm: 8, busy: 30, idle: 1 }
const idleAfterMs = 5 * 60_000

export const wallpaperIdle = (idleMs: number) => idleMs >= idleAfterMs

export function wallpaperDelayMs({ idleMs, busy, calm = fps.calm }: { idleMs: number; busy: boolean; calm?: number }): number {
  if (busy) return 1000 / fps.busy
  return 1000 / (wallpaperIdle(idleMs) ? Math.min(calm, fps.idle) : calm)
}

const everywhere = () => true
const clickStrength = 3
const trailStrength = 0.6

export function setWallpaperAnimating(on: boolean): void {
  animating = on
}

export const wantsWallpaper = (state: State) => findScene(state.config.wallpaper.scene) !== null

/**
 * Returns whether the wallpaper should keep moving. A frozen pass repaints the last picture without asking the scene;
 * a still pass keeps the border already restored from the last full frame, buttons and their click targets included.
 */
export function drawWallpaper(frame: Frame, rect: Rect, state: State, look: Inks, pass: "live" | "frozen" | "still", number?: number): boolean {
  const scene = wallpaperScene(state.config.wallpaper)
  showing = scene
  if (!scene) return false
  const date = new Date(state.now)
  const target = targetMood(state.config.wallpaper.mood, date)
  mood = mood ? easeMood(mood, target, state.now - moodAt) : target
  moodAt = state.now
  const inner = pass === "still" ? boxInner(rect) : drawPondFrame(frame, rect, state, scene, look, number)
  if (inner.columns <= 0 || inner.rows <= 0) return false
  const fits = canvas !== null && canvas.width === inner.columns && canvas.height === inner.rows * 2
  if (pass === "frozen" && fits && canvas) {
    const { width } = canvas
    drawShader(frame, inner, (x, y) => shown[y * width + x] ?? 0)
    return false
  }
  if (!canvas || !fits) {
    canvas = createCanvas(inner.columns, inner.rows * 2)
    steady = createSteady()
    ripples = null
  }
  if (!ripples || ripplesFor !== scene) {
    ripples = createRipples(canvas.width, canvas.height)
    ripplesFor = scene
    shored = false
  }
  const water = scene.surface === "water"
  if (water && pass === "live") stirWithPointer(frame, inner)
  else if (pass === "live") touchWithPointer(inner, scene)
  ripples.advance(state.now - rippledAt)
  rippledAt = state.now
  startedAt ??= state.now
  const seconds = (state.now - startedAt) / 1000
  scene.draw(canvas, seconds, mood)
  if (water && !shored) {
    ripples.shore(scene.wet?.bind(scene) ?? null)
    shored = true
  }
  if (water) ripples.refract(canvas)
  const failure = "failure" in scene && typeof scene.failure === "string" ? scene.failure : null
  if (failure) {
    text(frame, inner.x, inner.y, failure, look.faint, inner)
    return false
  }
  grade(canvas, mood)
  scene.lights?.(canvas, seconds, mood)
  if (scene.weather === "snow") snow(canvas, seconds, mood)
  else rain(canvas, seconds, mood, water ? (scene.wet?.bind(scene) ?? everywhere) : null)
  shown = steady.settle(canvas.pixels)
  const { width } = canvas
  drawShader(frame, inner, (x, y) => shown[y * width + x] ?? 0)
  return pass !== "frozen"
}

/** Pixel coordinates of a cell inside the pond, at the middle of its two half-block pixels. */
const pondPixel = (inner: Rect, x: number, y: number) => ({ x: x - inner.x + 0.5, y: (y - inner.y) * 2 + 1 })

function stirWithPointer(frame: Frame, inner: Rect): void {
  onClick(inner, (x, y) => {
    const at = pondPixel(inner, x, y)
    ripples?.drop(at.x, at.y, clickStrength)
  })
  const { x, y } = frame.pointer
  const over = x >= inner.x && x < inner.x + inner.columns && y >= inner.y && y < inner.y + inner.rows
  if (over && pointerAt && (pointerAt.x !== x || pointerAt.y !== y)) {
    const at = pondPixel(inner, x, y)
    ripples?.drop(at.x, at.y, trailStrength)
  }
  pointerAt = over ? { x, y } : null
}

function touchWithPointer(inner: Rect, scene: Scene): void {
  const { touch } = scene
  if (!touch) return
  onClick(inner, (x, y) => {
    const at = pondPixel(inner, x, y)
    touch.call(scene, Math.floor(at.x), Math.floor(at.y))
  })
}

function drawPondFrame(frame: Frame, rect: Rect, state: State, scene: Scene, look: Inks, number: number | undefined): Rect {
  const right = mood ? moodName(state.config.wallpaper.mood, mood, new Date(state.now).getHours(), scene.weather) : ""
  const fish = shownFish(state.config.wallpaper)
  const name = fish ? `${scene.name} · ${fish}` : scene.name
  const buttons = [
    { label: "scene", hotkey: "c", onPress: () => nextScene(state) },
    ...(fish ? [{ label: "fish", hotkey: "f", onPress: () => nextFish(state) }] : []),
    { label: "mood", hotkey: "d", onPress: () => stepMood(state, 1) },
  ]
  return drawBoxFrame(frame, rect, { ...(number === undefined ? {} : { number }), name: name.toLowerCase(), buttons, right }, look)
}
