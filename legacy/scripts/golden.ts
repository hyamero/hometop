/**
 * Records 0.1.0's screens, wallpaper pixels and `Math` results as golden fixtures for the Rust port.
 * `node scripts/golden.ts <outDir>` writes them all; run with TZ=UTC.
 */
import { execFile } from "node:child_process"
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { availableParallelism } from "node:os"
import { join } from "node:path"
import { fileURLToPath } from "node:url"
import { promisify } from "node:util"
import { createTestApp, type TestCell } from "tui"
import { handleKey, type State, visibleTools } from "../src/state.ts"
import type { TabId } from "../src/tabs.ts"
import { drawApp } from "../src/view/root.ts"
import { invalidateStill, requestWallpaperFrame } from "../src/view/still.ts"
import { wallpaperShown } from "../src/view/wallpaper.ts"
import { createCanvas, grade, rain, snow } from "../src/wallpaper/canvas.ts"
import { type FishKind, fishKinds, type FishSetting } from "../src/wallpaper/fish.ts"
import { type MoodSetting, targetMood } from "../src/wallpaper/mood.ts"
import { createScenes } from "../src/wallpaper/places/index.ts"
import { builtInScenes } from "../src/wallpaper/scenes.ts"
import { fixtureNow, fixtureState } from "../test/view/fixture-state.ts"
import { hover } from "../test/view/helpers.ts"

type Patch = {
  tab?: 0 | 1 | 2
  hidden?: Partial<Record<TabId, string[]>>
  scene?: string
  fish?: FishSetting
  mood?: MoodSetting
  menu?: { page: "main" | "options" | "help"; index: number }
  nowOffsetMs?: number
  tweak?: string
}

type Scenario = {
  name: string
  columns: number
  rows: number
  patch?: Patch
  keys?: string[]
  hover?: [number, number]
  click?: [number, number]
  frames?: number
}

const scenariosPath = fileURLToPath(new URL("../../tests/golden/scenarios.json", import.meta.url))
const self = fileURLToPath(import.meta.url)
const frameMs = 125
const defaultColor = "------"

const tweaks: Record<string, (state: State) => void> = {
  "limit-red-95": (state) => {
    const tool = visibleTools(state)[0]
    const window = tool ? state.limits[tool]?.value?.windows[0] : undefined
    if (!window) throw new Error("limit-red-95: no visible tool with a limit window")
    window.usedPercent = 95
  },
}

const patchKeys = new Set(["tab", "hidden", "scene", "fish", "mood", "menu", "nowOffsetMs", "tweak"])

function applyPatch(state: State, patch: Patch): void {
  for (const key of Object.keys(patch)) if (!patchKeys.has(key)) throw new Error(`unknown patch field ${key}`)
  if (patch.tab !== undefined) state.tab = patch.tab
  for (const [tab, ids] of Object.entries(patch.hidden ?? {})) state.config.hidden[tab as TabId] = [...(ids ?? [])]
  if (patch.scene !== undefined) state.config.wallpaper.scene = patch.scene
  if (patch.fish !== undefined) state.config.wallpaper.fish = patch.fish
  if (patch.mood !== undefined) state.config.wallpaper.mood = patch.mood
  if (patch.menu !== undefined) state.menu = { ...patch.menu }
  if (patch.nowOffsetMs !== undefined) state.now += patch.nowOffsetMs
  if (patch.tweak !== undefined) {
    const tweak = tweaks[patch.tweak]
    if (!tweak) throw new Error(`unknown tweak ${patch.tweak}`)
    tweak(state)
  }
}

const keyNames = new Set(["tab", "shift+tab", "escape", "enter", "up", "down", "left", "right", "space"])

function checkedKey(key: string): string {
  if (keyNames.has(key) || [...key].length === 1) return key
  throw new Error(`unknown key ${key}`)
}

function runs(values: Iterable<string>): string {
  const parts: string[] = []
  let current: string | null = null
  let count = 0
  for (const value of values) {
    if (value === current) {
      count++
      continue
    }
    if (current !== null) parts.push(`${current}*${count}`)
    current = value
    count = 1
  }
  if (current !== null) parts.push(`${current}*${count}`)
  return parts.join(" ")
}

const hex6 = (color: number) => (color & 0xffffff).toString(16).padStart(6, "0")

function colorText(color: string | number): string {
  if (color === "default") return defaultColor
  if (typeof color === "string" && /^#[0-9a-f]{6}$/.test(color)) return color.slice(1)
  throw new Error(`a cell has colour ${color}, which the fixture format cannot hold`)
}

const attributeFlags: [keyof TestCell, string][] = [
  ["bold", "b"],
  ["dim", "d"],
  ["italic", "i"],
  ["underline", "u"],
  ["strikethrough", "s"],
  ["inverse", "r"],
]

function flagsOf(cell: TestCell): string {
  const flags = attributeFlags.filter(([attribute]) => cell[attribute] === true).map(([, flag]) => flag)
  return flags.length > 0 ? flags.join("") : "-"
}

function readScenarios(): Scenario[] {
  return JSON.parse(readFileSync(scenariosPath, "utf8")) as Scenario[]
}

function recordScreen(name: string, outDir: string): void {
  const scenario = readScenarios().find((entry) => entry.name === name)
  if (!scenario) throw new Error(`no scenario ${name}`)
  const state = fixtureState()
  applyPatch(state, scenario.patch ?? {})
  const { columns, rows } = scenario
  const app = createTestApp({
    columns,
    rows,
    mouse: true,
    view: (frame) => drawApp(frame, state),
    keys: (key) => {
      // app.ts onKey drops the still cache on every key and mouse report, a click's release included.
      invalidateStill()
      return handleKey(state, key)
    },
  })
  for (const key of scenario.keys ?? []) app.press(checkedKey(key))
  if (scenario.hover) hover(app, scenario.hover[0], scenario.hover[1])
  if (scenario.click) app.click(scenario.click[0], scenario.click[1])
  for (let frame = 0; frame < (scenario.frames ?? 0); frame++) {
    if (!wallpaperShown()) throw new Error(`${name}: frames need a wallpaper on screen`)
    state.now += frameMs
    requestWallpaperFrame()
    app.frame.redraw()
    app.settle()
  }
  const text = app.screen()
  if (text.length !== rows) throw new Error(`${name}: screen has ${text.length} rows`)
  const colors = (pick: "fg" | "bg") =>
    Array.from({ length: rows }, (_, y) => runs(Array.from({ length: columns }, (_, x) => colorText(app.cell(x, y)[pick]))))
  const attributes = Array.from({ length: rows }, (_, y) => runs(Array.from({ length: columns }, (_, x) => flagsOf(app.cell(x, y)))))
  const lines = [`${columns} ${rows}`, ...text, ...colors("fg"), ...colors("bg"), ...attributes]
  writeFileSync(join(outDir, "screens", `${name}.txt`), `${lines.join("\n")}\n`)
}

const pixelMoods: MoodSetting[] = ["day", "night", "rain"]
const pixelSeconds = [0, 7.5]
const pixelSize = { width: 160, height: 80 }
const fishSeconds = 3
const fishMood: MoodSetting = "day"
const fishSize = { width: 120, height: 60 }

/**
 * The last of a fresh scene's frames drawn every `frameMs` from 0 to `seconds`, as the wallpaper timer would, so a
 * pond's phase and its swimmers' travel build up.
 */
function pixels(sceneId: string, mood: MoodSetting, seconds: number, width: number, height: number, fish: FishKind | null): string {
  const { scenes, ponds } = createScenes()
  const scene = scenes.find((entry) => entry.id === sceneId)
  if (!scene) throw new Error(`no scene ${sceneId}`)
  if (fish) {
    const pond = ponds.find((entry) => entry === scene)
    if (!pond) throw new Error(`${sceneId} holds no fish`)
    pond.stock(fish)
  }
  const look = targetMood(mood, new Date(fixtureNow))
  const canvas = createCanvas(width, height)
  const water = scene.surface === "water"
  const frames = Math.round((seconds * 1000) / frameMs)
  if (frames * frameMs !== seconds * 1000) throw new Error(`${seconds}s is not a whole number of frames`)
  for (let frame = 0; frame <= frames; frame++) {
    const at = (frame * frameMs) / 1000
    scene.draw(canvas, at, look)
    grade(canvas, look)
    scene.lights?.(canvas, at, look)
    if (scene.weather === "snow") snow(canvas, at, look)
    else rain(canvas, at, look, water ? (scene.wet?.bind(scene) ?? (() => true)) : null)
  }
  const lines = [`${width} ${height}`]
  for (let y = 0; y < height; y++) lines.push(runs(Array.from(canvas.pixels.subarray(y * width, (y + 1) * width), hex6)))
  return `${lines.join("\n")}\n`
}

function recordPixels(outDir: string): void {
  const ponds = new Set(createScenes().ponds.map((pond) => pond.id))
  for (const scene of builtInScenes) {
    for (const mood of pixelMoods) {
      for (const seconds of pixelSeconds) {
        const { width, height } = pixelSize
        writeFileSync(join(outDir, "pixels", `${scene.id}-${mood}-${seconds}s-${width}x${height}.txt`), pixels(scene.id, mood, seconds, width, height, null))
      }
    }
    if (!ponds.has(scene.id)) continue
    for (const fish of fishKinds) {
      const { width, height } = fishSize
      writeFileSync(join(outDir, "pixels", `${scene.id}-${fish}-${fishMood}-${fishSeconds}s-${width}x${height}.txt`), pixels(scene.id, fishMood, fishSeconds, width, height, fish))
    }
  }
}

function mulberry32(seed: number): () => number {
  let state = seed >>> 0
  return () => {
    state = (state + 0x6d2b79f5) >>> 0
    let value = state
    value = Math.imul(value ^ (value >>> 15), value | 1)
    value ^= value + Math.imul(value ^ (value >>> 7), value | 61)
    return ((value ^ (value >>> 14)) >>> 0) / 4294967296
  }
}

const jsmathSeed = 20261211
const jsmathCount = 2000

/** Draws from the ranges the wallpaper feeds `Math`: wide spans, unit spans, values near zero, and `hash`'s products. */
function sampler(random: () => number): () => number {
  const uniform = (low: number, high: number) => low + (high - low) * (random() + random() / 4294967296)
  let turn = 0
  return () => {
    const kind = turn++ % 5
    if (kind === 0) return uniform(-1e4, 1e4)
    if (kind === 1) return uniform(0, 1)
    if (kind === 2) return (random() < 0.5 ? -1 : 1) * uniform(0, 1) * 10 ** -Math.floor(random() * 30)
    if (kind === 3) return uniform(-1e3, 1e3) * 43758.5453
    return Math.floor(uniform(-500, 500)) * 12.9898 + 78.233 + (random() < 0.5 ? 0 : 0.7)
  }
}

function bits(value: number): string {
  const view = new DataView(new ArrayBuffer(8))
  view.setFloat64(0, value)
  return view.getBigUint64(0).toString(16).padStart(16, "0")
}

const exponents = [-4, -3, -2, -1, 0, 1, 2, 3, 4, 0.5, -0.5, 1.5, 2.5]

function recordJsmath(outDir: string): void {
  const next = sampler(mulberry32(jsmathSeed))
  const random = mulberry32(jsmathSeed + 1)
  const unary: [string, (x: number) => number, (x: number) => number][] = [
    ["sin", Math.sin, (x) => x],
    ["cos", Math.cos, (x) => x],
    ["tan", Math.tan, (x) => x],
    ["exp", Math.exp, (x) => x % 745],
    ["log", Math.log, Math.abs],
    ["log10", Math.log10, Math.abs],
    ["sqrt", Math.sqrt, Math.abs],
  ]
  const power = (): [number, number] => {
    const exponent = random() < 0.5 ? (exponents[Math.floor(random() * exponents.length)] ?? 2) : (random() - 0.5) * 20
    const base = next()
    return [Number.isInteger(exponent) ? base : Math.abs(base), exponent]
  }
  const binary: [string, (a: number, b: number) => number, () => [number, number]][] = [
    ["atan2", Math.atan2, () => [next(), next()]],
    ["pow", Math.pow, power],
    ["hypot", Math.hypot, () => [next(), next()]],
    ["**", (a, b) => a ** b, power],
  ]
  const table: Record<string, string[][]> = {}
  for (const [name, fn, domain] of unary) {
    table[name] = Array.from({ length: jsmathCount }, () => {
      const x = domain(next())
      return [bits(x), bits(fn(x))]
    })
  }
  for (const [name, fn, inputs] of binary) {
    table[name] = Array.from({ length: jsmathCount }, () => {
      const [a, b] = inputs()
      return [bits(a), bits(b), bits(fn(a, b))]
    })
  }
  const body = Object.entries(table)
    .map(([name, rows]) => `  ${JSON.stringify(name)}: [\n${rows.map((row) => `    ${JSON.stringify(row)}`).join(",\n")}\n  ]`)
    .join(",\n")
  writeFileSync(join(outDir, "jsmath.json"), `{\n${body}\n}\n`)
}

function recordFixtureState(outDir: string): void {
  const json = JSON.stringify(fixtureState(), (_key, value: unknown) => (value instanceof Map ? Object.fromEntries([...value].map(([pid, entry]) => [String(pid), entry])) : value), 2)
  writeFileSync(join(outDir, "fixture-state.json"), `${json}\n`)
}

async function recordScreens(outDir: string): Promise<void> {
  const run = promisify(execFile)
  const queue = readScenarios().map((scenario) => scenario.name)
  if (new Set(queue).size !== queue.length) throw new Error("scenario names repeat")
  const worker = async () => {
    for (let name = queue.shift(); name !== undefined; name = queue.shift()) await run(process.execPath, [self, "--screen", name, outDir])
  }
  await Promise.all(Array.from({ length: Math.max(1, availableParallelism()) }, worker))
}

async function main(args: string[]): Promise<void> {
  if (process.env.TZ !== "UTC") throw new Error("run with TZ=UTC: the fixtures are recorded in UTC")
  if (args[0] === "--screen" && args[1] && args[2]) {
    recordScreen(args[1], args[2])
    return
  }
  const outDir = args[0]
  if (!outDir || args.length !== 1) throw new Error("usage: node scripts/golden.ts <outDir>")
  for (const dir of ["screens", "pixels"]) {
    rmSync(join(outDir, dir), { recursive: true, force: true })
    mkdirSync(join(outDir, dir), { recursive: true })
  }
  recordJsmath(outDir)
  recordFixtureState(outDir)
  recordPixels(outDir)
  await recordScreens(outDir)
}

await main(process.argv.slice(2))
