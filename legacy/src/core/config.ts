import { mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { boxIds, type TabId, tabs } from "../tabs.ts"
import { type FishSetting, fishSettings } from "../wallpaper/fish.ts"
import { type MoodSetting, moodSettings } from "../wallpaper/mood.ts"
import type { Env } from "./paths.ts"
import type { ToolId } from "./types.ts"

export const intervals = [1000, 2000, 5000] as const
export type Interval = (typeof intervals)[number]

export type Config = {
  hidden: Record<TabId, string[]>
  untickedTools: ToolId[]
  /** null until the user picks, so the default can follow whether this Mac can read them. */
  temps: boolean | null
  intervalMs: Interval
  wallpaper: { scene: string; fish: FishSetting; mood: MoodSetting }
}

const toolIds: readonly ToolId[] = ["claude", "codex", "opencode", "gemini", "copilot"]

export function defaultConfig(): Config {
  return { hidden: { overview: [], system: [], ai: [] }, untickedTools: [], temps: null, intervalMs: 2000, wallpaper: { scene: "nebula", fish: "auto", mood: "auto" } }
}

/** Ponds that have been taken out, and the pond each one's users move to. */
const retiredScenes = new Set(["garden", "lanterns", "frozen", "stream", "zen"])
const retiredSceneHome = "lily"

const stringsIn = (value: unknown, allowed: readonly string[]): string[] =>
  Array.isArray(value) ? value.filter((entry): entry is string => typeof entry === "string" && allowed.includes(entry)) : []

export function parseConfig(text: string, defaults: Config): Config {
  let raw: Record<string, unknown>
  try {
    const parsed: unknown = JSON.parse(text)
    if (typeof parsed !== "object" || parsed === null) return defaults
    raw = parsed as Record<string, unknown>
  } catch {
    return defaults
  }
  const hiddenRaw = typeof raw.hidden === "object" && raw.hidden !== null ? (raw.hidden as Record<string, unknown>) : {}
  const hidden = Object.fromEntries(tabs.map((tab, index) => [tab.id, stringsIn(hiddenRaw[tab.id], boxIds(index))])) as Record<TabId, string[]>
  const interval = intervals.find((value) => value === raw.intervalMs)
  const wallpaper = typeof raw.wallpaper === "object" && raw.wallpaper !== null ? (raw.wallpaper as Record<string, unknown>) : {}
  const saved = typeof wallpaper.scene === "string" && wallpaper.scene !== "" ? wallpaper.scene : defaults.wallpaper.scene
  const scene = retiredScenes.has(saved) ? retiredSceneHome : saved
  const fish = fishSettings.find((value) => value === wallpaper.fish) ?? defaults.wallpaper.fish
  const mood = moodSettings.find((value) => value === wallpaper.mood) ?? defaults.wallpaper.mood
  return {
    hidden,
    untickedTools: stringsIn(raw.untickedTools, toolIds) as ToolId[],
    temps: typeof raw.temps === "boolean" ? raw.temps : null,
    intervalMs: interval ?? defaults.intervalMs,
    wallpaper: { scene, fish, mood },
  }
}

export function loadConfig(path: string, defaults: Config): Config {
  try {
    return parseConfig(readFileSync(path, "utf8"), defaults)
  } catch {
    return defaults
  }
}

export function saveConfig(path: string, config: Config): void {
  mkdirSync(dirname(path), { recursive: true })
  const temporary = `${path}.${process.pid}.tmp`
  writeFileSync(temporary, `${JSON.stringify(config, null, 2)}\n`)
  renameSync(temporary, path)
}

const configDir = (env: Env) => join(env.vars.XDG_CONFIG_HOME || join(env.home, ".config"), "hometop")

export function configPath(env: Env): string {
  return join(configDir(env), "config.json")
}

export function wallpapersDir(env: Env): string {
  return join(configDir(env), "wallpapers")
}
