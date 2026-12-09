import { readdirSync, statSync } from "node:fs"
import { basename, extname, join } from "node:path"
import { pathToFileURL } from "node:url"
import type { Scene } from "./scenes.ts"

export type GuardedScene = Scene & { failure: string | null }

const scriptExtensions = new Set([".js", ".mjs"])
const slowMs = 25
const judgedFrames = 30

function listScripts(dir: string): string[] {
  try {
    return readdirSync(dir)
      .filter((file) => scriptExtensions.has(extname(file)))
      .sort()
  } catch {
    return []
  }
}

async function loadScript(path: string): Promise<Scene | null> {
  try {
    const version = statSync(path).mtimeMs
    const script: Record<string, unknown> = await import(`${pathToFileURL(path).href}?v=${version}`)
    const draw = script.draw
    if (typeof draw !== "function") return null
    const file = basename(path, extname(path))
    return {
      id: `custom:${file}`,
      name: typeof script.name === "string" && script.name !== "" ? script.name : file,
      ...(script.surface === "water" ? { surface: "water" as const } : {}),
      draw: (canvas, seconds, mood) => draw(canvas, seconds, mood),
    }
  } catch {
    return null
  }
}

/** The query string makes a script edited since the last scan load afresh: ES modules are cached by URL. */
export async function loadCustomScenes(dir: string): Promise<Scene[]> {
  const scenes = await Promise.all(listScripts(dir).map((file) => loadScript(join(dir, file))))
  return scenes.filter((scene): scene is Scene => scene !== null)
}

export function guardScene(scene: Scene, clock: () => number = () => performance.now()): GuardedScene {
  const spent: number[] = []
  const guarded: GuardedScene = {
    ...scene,
    failure: null,
    draw: (canvas, seconds, mood) => {
      if (guarded.failure) return
      const start = clock()
      try {
        scene.draw(canvas, seconds, mood)
      } catch (error) {
        guarded.failure = `${scene.name} stopped: ${error instanceof Error ? error.message : String(error)}`
        return
      }
      spent.push(clock() - start)
      if (spent.length > judgedFrames) spent.shift()
      const average = spent.reduce((sum, ms) => sum + ms, 0) / spent.length
      if (spent.length === judgedFrames && average > slowMs) guarded.failure = `${scene.name} stopped: too slow (${Math.round(average)} ms a frame)`
    },
  }
  return guarded
}
