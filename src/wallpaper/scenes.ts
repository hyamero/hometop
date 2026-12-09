import { createAxolotl } from "./axolotl.ts"
import type { Canvas } from "./canvas.ts"
import { createKoi } from "./koi.ts"
import type { Mood } from "./mood.ts"

/** A wallpaper: built in, or a script in the wallpapers folder. hometop grades the light and adds rain afterwards. */
export type Scene = {
  id: string
  name: string
  /** Water scenes get ripple rings when it rains. */
  surface?: "water"
  draw(canvas: Canvas, seconds: number, mood: Mood): void
}

export const noScene = { id: "none", name: "None" }
export const builtInScenes: Scene[] = [createKoi(), createAxolotl()]

let customScenes: Scene[] = []

export function setCustomScenes(scenes: Scene[]): void {
  customScenes = scenes
}

export function sceneChoices(): { id: string; name: string }[] {
  return [...builtInScenes, ...customScenes, noScene]
}

export function findScene(id: string): Scene | null {
  if (id === noScene.id) return null
  return [...builtInScenes, ...customScenes].find((scene) => scene.id === id) ?? builtInScenes[0] ?? null
}
