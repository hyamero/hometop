import type { Canvas } from "./canvas.ts"
import type { FishKind, FishSetting } from "./fish.ts"
import type { Mood } from "./mood.ts"
import { createPonds } from "./places/index.ts"
import type { Pond } from "./pond.ts"

/** A wallpaper: built in, or a script in the wallpapers folder. hometop grades the light and adds rain afterwards. */
export type Scene = {
  id: string
  name: string
  /** Water scenes get ripple rings when it rains. */
  surface?: "water"
  /** Snow scenes get snow instead of rain. */
  weather?: "snow"
  draw(canvas: Canvas, seconds: number, mood: Mood): void
  /** Lanterns and other lights, drawn after grading so night does not dim them. */
  lights?(canvas: Canvas, seconds: number, mood: Mood): void
  /** Where ripples can run, once the scene has drawn at this size. Left out, they run everywhere. */
  wet?(x: number, y: number): boolean
}

export const noScene = { id: "none", name: "None" }
export const builtInScenes: Pond[] = createPonds()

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

type WallpaperSetting = { scene: string; fish: FishSetting }

const pondShowing = (scene: Scene | null) => builtInScenes.find((pond) => pond === scene) ?? null

/** The fish the wallpaper shows, or null when it shows no pond. */
export function shownFish(wallpaper: WallpaperSetting): FishKind | null {
  const pond = pondShowing(findScene(wallpaper.scene))
  if (!pond) return null
  return wallpaper.fish === "auto" ? pond.fish : wallpaper.fish
}

/** The scene the wallpaper shows, with its pond stocked with the chosen fish. */
export function wallpaperScene(wallpaper: WallpaperSetting): Scene | null {
  const scene = findScene(wallpaper.scene)
  const fish = shownFish(wallpaper)
  if (fish) pondShowing(scene)?.stock(fish)
  return scene
}
