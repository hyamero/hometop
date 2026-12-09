import { type Key, matchesShortcut } from "tui"
import type { Calendar } from "./collectors/github.ts"
import type { Proc, SystemSample } from "./collectors/system.ts"
import type { Owner } from "./core/greeting.ts"
import type { Limits, ToolId } from "./core/types.ts"
import type { UsageSnapshot } from "./logs/messages.ts"
import { providers } from "./providers/index.ts"
import { tabAt } from "./view/header.ts"
import { isPointerMove } from "./view/hover.ts"

export type Tab = 0 | 1 | 2 | 3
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
  procSort: "cpu" | "mem"
  procOffset: number
  detected: ToolId[]
  limits: Partial<Record<ToolId, LimitsState>>
  usage: UsageSnapshot | null
  usageError: string | null
  indexing: { done: number; total: number } | null
  github: { calendar: Calendar | null; at: number; error: string | null }
  owner: Owner
}

export const historyLength = 120
export const sampleEveryMs = 2_000
const recentMs = 30 * 24 * 60 * 60 * 1000

export function initialState(now: number, owner: Owner = { override: null, account: "" }): State {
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
    detected: [],
    limits: {},
    usage: null,
    usageError: null,
    indexing: null,
    github: { calendar: null, at: 0, error: null },
    owner,
  }
}

function hasRecentUsage(state: State, tool: ToolId): boolean {
  const last = state.usage?.lastActivity[tool]
  return last !== undefined && state.now - last <= recentMs
}

export function visibleTools(state: State): ToolId[] {
  const registryOrder = providers.map((provider) => provider.id)
  const visible = state.detected.filter((tool) => {
    const hasLimits = Boolean(state.limits[tool]?.value)
    if (tool === "copilot") return hasLimits
    return hasLimits || hasRecentUsage(state, tool) || state.indexing !== null
  })
  const activity = (tool: ToolId) => state.usage?.lastActivity[tool] ?? -1
  return visible.sort((a, b) => activity(b) - activity(a) || registryOrder.indexOf(a) - registryOrder.indexOf(b))
}

function setTab(state: State, tab: number): true {
  state.tab = (((tab % 4) + 4) % 4) as Tab
  return true
}

export function handleKey(state: State, key: Key): boolean {
  if (key.name === "mouse") {
    if (isPointerMove(key)) return true
    if (key.mouse?.action !== "press" || key.mouse.y !== 0) return false
    const tab = tabAt(key.mouse.x)
    return tab === null ? false : setTab(state, tab)
  }
  if (matchesShortcut(key, "shift+tab")) return setTab(state, state.tab - 1)
  if (matchesShortcut(key, "tab")) return setTab(state, state.tab + 1)
  if (key.name === "char" && /^[1-4]$/.test(key.text)) return setTab(state, Number(key.text) - 1)
  if (state.tab !== 1) return false
  if (matchesShortcut(key, "c")) {
    state.procSort = "cpu"
    state.procOffset = 0
    return true
  }
  if (matchesShortcut(key, "m")) {
    state.procSort = "mem"
    state.procOffset = 0
    return true
  }
  if (matchesShortcut(key, "down")) {
    state.procOffset = Math.min(state.procOffset + 1, Math.max(0, state.processes.length - 1))
    return true
  }
  if (matchesShortcut(key, "up")) {
    state.procOffset = Math.max(0, state.procOffset - 1)
    return true
  }
  return false
}
