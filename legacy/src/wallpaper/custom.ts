import { readdirSync, statSync } from "node:fs"
import { basename, extname, join } from "node:path"
import { pathToFileURL } from "node:url"
import { Worker } from "node:worker_threads"
import type { Scene } from "./scenes.ts"

export type CustomScene = Scene & { version: number }
export type GuardedScene = Scene & { failure: string | null }

const scriptExtensions = new Set([".js", ".mjs"])
const slowMs = 25
const stallMs = 250
const judgedFrames = 30
const defaultLoadTimeoutMs = 2000

function listScripts(dir: string): string[] {
  try {
    return readdirSync(dir)
      .filter((file) => scriptExtensions.has(extname(file)))
      .sort()
  } catch {
    return []
  }
}

/** A module that loops or waits forever at load would freeze hometop, so a throwaway worker loads it first. */
function loadsInTime(url: string, timeoutMs: number): Promise<boolean> {
  return new Promise((resolve) => {
    const code = `const { parentPort } = require("node:worker_threads")
import(${JSON.stringify(url)}).then(() => parentPort.postMessage(true), () => parentPort.postMessage(false))`
    const worker = new Worker(code, { eval: true })
    const finish = (loaded: boolean) => {
      clearTimeout(timer)
      void worker.terminate()
      resolve(loaded)
    }
    const timer = setTimeout(() => finish(false), timeoutMs)
    worker.on("message", (loaded) => finish(loaded === true))
    worker.on("error", () => finish(false))
    worker.on("exit", () => finish(false))
  })
}

/** The query string makes a script edited since the last scan load afresh: ES modules are cached by URL. */
async function loadScript(path: string, timeoutMs: number): Promise<CustomScene | null> {
  try {
    const version = statSync(path).mtimeMs
    const url = `${pathToFileURL(path).href}?v=${version}`
    if (!(await loadsInTime(url, timeoutMs))) return null
    const script: Record<string, unknown> = await import(url)
    const draw = script.draw
    if (typeof draw !== "function") return null
    const file = basename(path, extname(path))
    return {
      id: `custom:${file}`,
      name: typeof script.name === "string" && script.name !== "" ? script.name : file,
      version,
      ...(script.surface === "water" ? { surface: "water" as const } : {}),
      draw: (canvas, seconds, mood) => draw(canvas, seconds, mood),
    }
  } catch {
    return null
  }
}

export async function loadCustomScenes(dir: string, { loadTimeoutMs = defaultLoadTimeoutMs } = {}): Promise<CustomScene[]> {
  const scenes = await Promise.all(listScripts(dir).map((file) => loadScript(join(dir, file), loadTimeoutMs)))
  return scenes.filter((scene): scene is CustomScene => scene !== null)
}

type GuardOptions = {
  clock?: () => number
  /** Failures by scene and file version, kept across scans so reopening Options does not revive a broken script. */
  failures?: Map<string, string>
}

export function guardScene(scene: Scene & { version?: number }, { clock = () => performance.now(), failures = new Map() }: GuardOptions = {}): GuardedScene {
  const key = `${scene.id}@${scene.version ?? ""}`
  const spent: number[] = []
  const fail = (reason: string) => {
    guarded.failure = `${scene.name} stopped: ${reason}`
    failures.set(key, guarded.failure)
  }
  const guarded: GuardedScene = {
    ...scene,
    failure: failures.get(key) ?? null,
    draw: (canvas, seconds, mood) => {
      if (guarded.failure) return
      const start = clock()
      let returned: unknown
      try {
        returned = scene.draw(canvas, seconds, mood)
      } catch (error) {
        fail(error instanceof Error ? error.message : String(error))
        return
      }
      if (returned instanceof Promise) {
        returned.catch(() => {})
        fail("draw must not be async")
        return
      }
      const took = clock() - start
      spent.push(took)
      if (spent.length > judgedFrames) spent.shift()
      const average = spent.reduce((sum, ms) => sum + ms, 0) / spent.length
      if (took > stallMs) fail(`too slow (${Math.round(took)} ms a frame)`)
      else if (spent.length === judgedFrames && average > slowMs) fail(`too slow (${Math.round(average)} ms a frame)`)
    },
  }
  return guarded
}
