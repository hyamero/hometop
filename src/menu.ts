import { type Key, matchesShortcut } from "tui"
import { intervals } from "./core/config.ts"
import type { ToolId } from "./core/types.ts"
import { providerFor } from "./providers/index.ts"
import { type MenuPage, type State, showsTemps } from "./state.ts"

export const mainItems: { page: MenuPage | "quit"; label: string; hotkey: string }[] = [
  { page: "options", label: "Options", hotkey: "o" },
  { page: "help", label: "Help", hotkey: "h" },
  { page: "quit", label: "Quit", hotkey: "q" },
]

export type OptionRow = {
  label: string
  value: string
  /** A headline, then paragraphs; the menu wraps them to fit. */
  description: string[]
  press: () => void
  step?: (direction: number) => void
}

function toggleTool(state: State, tool: ToolId): void {
  const unticked = state.config.untickedTools
  state.config.untickedTools = unticked.includes(tool) ? unticked.filter((entry) => entry !== tool) : [...unticked, tool]
}

function stepInterval(state: State, direction: number): void {
  const index = intervals.indexOf(state.config.intervalMs)
  state.config.intervalMs = intervals[(index + direction + intervals.length) % intervals.length] ?? 2000
}

export const tickMark = (on: boolean) => (on ? "✓" : "☐")

export function optionRows(state: State): OptionRow[] {
  const tools = state.detected.map((tool) => ({
    label: `${tickMark(!state.config.untickedTools.includes(tool))} ${providerFor(tool).name}`,
    value: "",
    description: [
      `Show ${providerFor(tool).name} on the Overview and AI tabs.`,
      "Unticked tools are hidden everywhere, and hometop stops checking their plan limits.",
    ],
    press: () => toggleTool(state, tool),
  }))
  return [
    ...tools,
    {
      label: `${tickMark(showsTemps(state))} Show temperatures`,
      value: "",
      description: [
        "Read CPU, SSD and battery temperatures.",
        "Needs the Xcode command-line tools, never sudo. Hidden when they are unavailable.",
      ],
      press: () => {
        state.config.temps = !showsTemps(state)
      },
    },
    {
      label: "Update interval",
      value: `◂ ${state.config.intervalMs / 1000} s ▸`,
      description: ["How often system stats refresh.", "Use ← and → to change it."],
      press: () => stepInterval(state, 1),
      step: (direction) => stepInterval(state, direction),
    },
  ]
}

function moveIndex(state: State, count: number, step: number): void {
  if (!state.menu) return
  state.menu.index = (state.menu.index + step + count) % count
}

function chooseMain(state: State, page: MenuPage | "quit"): void {
  if (page === "quit") state.quitting = true
  else state.menu = { page, index: 0 }
}

export function menuKey(state: State, key: Key): boolean {
  const menu = state.menu
  if (!menu) return false
  if (matchesShortcut(key, "escape")) {
    state.menu = menu.page === "main" ? null : { page: "main", index: 0 }
    return true
  }
  if (matchesShortcut(key, "m")) {
    state.menu = null
    return true
  }
  if (menu.page === "main") {
    const hotkey = mainItems.find((item) => key.name === "char" && item.hotkey === key.text)
    if (hotkey) chooseMain(state, hotkey.page)
    if (matchesShortcut(key, "up")) moveIndex(state, mainItems.length, -1)
    if (matchesShortcut(key, "down")) moveIndex(state, mainItems.length, 1)
    const selected = mainItems[menu.index]
    if (matchesShortcut(key, "enter") && selected) chooseMain(state, selected.page)
    return true
  }
  if (menu.page === "options") {
    const rows = optionRows(state)
    const row = rows[menu.index]
    if (matchesShortcut(key, "up")) moveIndex(state, rows.length, -1)
    if (matchesShortcut(key, "down")) moveIndex(state, rows.length, 1)
    if ((matchesShortcut(key, "enter") || matchesShortcut(key, "space")) && row) row.press()
    if (matchesShortcut(key, "left")) row?.step?.(-1)
    if (matchesShortcut(key, "right")) row?.step?.(1)
  }
  return true
}
