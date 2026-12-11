import { type Key, matchesShortcut } from "tui"
import type { Calendar } from "./collectors/github.ts"
import type { Proc, SystemSample } from "./collectors/system.ts"
import type { Temps } from "./collectors/temps.ts"
import { type Config, defaultConfig } from "./core/config.ts"
import type { Owner } from "./core/greeting.ts"
import type { Limits, ToolId } from "./core/types.ts"
import type { UsageSnapshot } from "./logs/messages.ts"
import { menuKey, stepMood, stepped } from "./menu.ts"
import { providers } from "./providers/index.ts"
import { boxIds, tabs } from "./tabs.ts"
import { clickAt } from "./view/clicks.ts"
import { fishSettings } from "./wallpaper/fish.ts"
import { noScene, sceneChoices, shownFish } from "./wallpaper/scenes.ts"
import { isPointerMove } from "./view/hover.ts"

export type Tab = 0 | 1 | 2
export type MenuPage = "main" | "options" | "help"
export type ProcSort = "cpu" | "mem"
export type LimitsState = { value: Limits | null; error: string | null; at: number }
export type State = {
  now: number
  tab: Tab
  system: SystemSample | null
  cpuHistory: number[]
  gpuHistory: number[]
  memHistory: number[]
  netHistory: { in: number; out: number }[]
  processes: Proc[]
  procSort: ProcSort
  procOffset: number
  procSelected: number
  procReverse: boolean
  /** Recent CPU percentages by pid, oldest first. */
  procHistory: Map<number, number[]>
  detected: ToolId[]
  limits: Partial<Record<ToolId, LimitsState>>
  usage: UsageSnapshot | null
  usageError: string | null
  indexing: { done: number; total: number } | null
  github: { calendar: Calendar | null; at: number; error: string | null }
  owner: Owner
  config: Config
  menu: { page: MenuPage; index: number } | null
  quitting: boolean
  temps: Temps | null
  tempsReadable: boolean
}

export const historyLength = 120
const procHistoryLength = 20

export function recordProcesses(state: State, processes: Proc[]): void {
  const history = new Map<number, number[]>()
  for (const proc of processes) history.set(proc.pid, [...(state.procHistory.get(proc.pid) ?? []), proc.cpu].slice(-procHistoryLength))
  state.procHistory = history
  state.processes = processes
  state.procSelected = Math.min(state.procSelected, Math.max(0, processes.length - 1))
}
const recentMs = 30 * 24 * 60 * 60 * 1000

export function initialState(now: number, owner: Owner = { override: null, account: "" }, config = defaultConfig()): State {
  return {
    now,
    tab: 0,
    system: null,
    cpuHistory: [],
    gpuHistory: [],
    memHistory: [],
    netHistory: [],
    processes: [],
    procSort: "cpu",
    procOffset: 0,
    procSelected: 0,
    procReverse: false,
    procHistory: new Map(),
    detected: [],
    limits: {},
    usage: null,
    usageError: null,
    indexing: null,
    github: { calendar: null, at: 0, error: null },
    owner,
    config,
    menu: null,
    quitting: false,
    temps: null,
    tempsReadable: false,
  }
}

function hasRecentUsage(state: State, tool: ToolId): boolean {
  const last = state.usage?.lastActivity[tool]
  return last !== undefined && state.now - last <= recentMs
}

export function visibleTools(state: State): ToolId[] {
  const registryOrder = providers.map((provider) => provider.id)
  const unticked = new Set(state.config.untickedTools)
  const visible = state.detected.filter((tool) => {
    if (unticked.has(tool)) return false
    const hasLimits = Boolean(state.limits[tool]?.value)
    if (tool === "copilot") return hasLimits
    return hasLimits || hasRecentUsage(state, tool) || state.indexing !== null
  })
  const activity = (tool: ToolId) => state.usage?.lastActivity[tool] ?? -1
  return visible.sort((a, b) => activity(b) - activity(a) || registryOrder.indexOf(a) - registryOrder.indexOf(b))
}

function setTab(state: State, tab: number): true {
  state.tab = (((tab % tabs.length) + tabs.length) % tabs.length) as Tab
  return true
}

export function tabSpec(state: State) {
  const spec = tabs[state.tab] ?? tabs[0]
  if (!spec) throw new Error("no tabs")
  return spec
}

export function hiddenBoxes(state: State): ReadonlySet<string> {
  return new Set(state.config.hidden[tabSpec(state).id])
}

export function toggleBox(state: State, id: string): void {
  const tab = tabSpec(state).id
  const hidden = state.config.hidden[tab]
  state.config.hidden[tab] = hidden.includes(id) ? hidden.filter((entry) => entry !== id) : [...hidden, id]
}

export function openMenu(state: State, page: MenuPage = "main"): true {
  state.menu = { page, index: 0 }
  return true
}

const procSorts: ProcSort[] = ["cpu", "mem"]

export function cycleSort(state: State, step: number): true {
  const index = procSorts.indexOf(state.procSort)
  state.procSort = procSorts[(index + step + procSorts.length) % procSorts.length] ?? "cpu"
  state.procOffset = 0
  state.procSelected = 0
  return true
}

export function nextScene(state: State): true {
  const ids = sceneChoices().map((scene) => scene.id).filter((id) => id !== noScene.id)
  state.config.wallpaper.scene = stepped(ids, state.config.wallpaper.scene, 1)
  return true
}

/** Steps past any fish that looks the same as the one swimming now, so every press changes the pond. */
export function nextFish(state: State): boolean {
  const { wallpaper } = state.config
  const shown = shownFish(wallpaper)
  if (!shown) return false
  let fish = wallpaper.fish
  do fish = stepped(fishSettings, fish, 1)
  while (shownFish({ ...wallpaper, fish }) === shown)
  wallpaper.fish = fish
  return true
}

const tabLetters = tabs.map((tab) => tab.label.charAt(0).toLowerCase())

export function handleKey(state: State, key: Key): boolean {
  if (key.name === "mouse") {
    if (isPointerMove(key)) return true
    if (key.mouse?.action !== "press") return false
    return clickAt(key.mouse.x, key.mouse.y)
  }
  if (state.menu) return menuKey(state, key)
  if (matchesShortcut(key, "shift+tab")) return setTab(state, state.tab - 1)
  if (matchesShortcut(key, "tab")) return setTab(state, state.tab + 1)
  if (matchesShortcut(key, "escape") || matchesShortcut(key, "m")) return openMenu(state)
  if (key.name === "char" && (key.text === "?" || key.text === "h")) return openMenu(state, "help")
  if (key.name === "char" && /^[1-9]$/.test(key.text)) {
    const id = boxIds(state.tab)[Number(key.text) - 1]
    if (id) toggleBox(state, id)
    return id !== undefined
  }
  if (key.name === "char" && key.text === "c") return nextScene(state)
  if (key.name === "char" && key.text === "f") return nextFish(state)
  if (key.name === "char" && key.text === "d") {
    stepMood(state, 1)
    return true
  }
  const letter = key.name === "char" ? tabLetters.indexOf(key.text) : -1
  if (letter >= 0) return setTab(state, letter)
  if (state.tab !== 1) return false
  if (matchesShortcut(key, "left")) return cycleSort(state, -1)
  if (matchesShortcut(key, "right")) return cycleSort(state, 1)
  if (matchesShortcut(key, "down")) {
    state.procSelected = Math.min(state.procSelected + 1, Math.max(0, state.processes.length - 1))
    return true
  }
  if (matchesShortcut(key, "up")) {
    state.procSelected = Math.max(0, state.procSelected - 1)
    return true
  }
  if (key.name === "char" && key.text === "r") {
    state.procReverse = !state.procReverse
    return true
  }
  return false
}

export const showsTemps = (state: State): boolean => state.config.temps ?? state.tempsReadable
