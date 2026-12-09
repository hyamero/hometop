import { type Key, matchesShortcut } from "tui"
import { intervals } from "./core/config.ts"
import type { ToolId } from "./core/types.ts"
import { providerFor } from "./providers/index.ts"
import { type MenuPage, type State, showsTemps } from "./state.ts"
import { fishSettings } from "./wallpaper/fish.ts"
import { moodSettings } from "./wallpaper/mood.ts"
import { sceneChoices, shownFish } from "./wallpaper/scenes.ts"

export const mainItems: { page: MenuPage | "quit"; label: string; hotkey: string }[] = [
  { page: "options", label: "Options", hotkey: "o" },
  { page: "help", label: "Help", hotkey: "h" },
  { page: "quit", label: "Quit", hotkey: "q" },
]

export type OptionRow = {
  section: string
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

export const stepped = <T>(list: readonly T[], current: T, direction: number): T =>
  list[(Math.max(0, list.indexOf(current)) + direction + list.length) % list.length] ?? current

function stepScene(state: State, direction: number): void {
  const ids = sceneChoices().map((scene) => scene.id)
  state.config.wallpaper.scene = stepped(ids, state.config.wallpaper.scene, direction)
}

function stepFish(state: State, direction: number): void {
  state.config.wallpaper.fish = stepped(fishSettings, state.config.wallpaper.fish, direction)
}

function fishName(state: State): string {
  const { wallpaper } = state.config
  const shown = shownFish(wallpaper)
  if (wallpaper.fish !== "auto") return capitalize(wallpaper.fish)
  return shown ? `Auto · ${shown}` : "Auto"
}

export function stepMood(state: State, direction: number): void {
  state.config.wallpaper.mood = stepped(moodSettings, state.config.wallpaper.mood, direction)
}

const capitalize = (value: string) => value.charAt(0).toUpperCase() + value.slice(1)
const choice = (value: string) => `◂ ${value} ▸`

export function optionRows(state: State): OptionRow[] {
  const tools = state.detected.map((tool) => ({
    section: "AI tools",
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
      section: "System",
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
      section: "System",
      label: "Update interval",
      value: `◂ ${state.config.intervalMs / 1000} s ▸`,
      description: ["How often system stats refresh.", "Use ← and → to change it."],
      press: () => stepInterval(state, 1),
      step: (direction) => stepInterval(state, direction),
    },
    {
      section: "Wallpaper",
      label: "Scene",
      value: choice(sceneChoices().find((scene) => scene.id === state.config.wallpaper.scene)?.name ?? state.config.wallpaper.scene),
      description: [
        "The place the pond shows in the spare rows.",
        "The wallpaper fills rows no box needs, above github on the Overview. Your own scripts in ~/.config/hometop/wallpapers appear here too.",
      ],
      press: () => stepScene(state, 1),
      step: (direction) => stepScene(state, direction),
    },
    {
      section: "Wallpaper",
      label: "Fish",
      value: choice(fishName(state)),
      description: [
        "What swims in the pond.",
        "Auto lets each place keep its own: koi under the lilies, ducks by the maple bridge, axolotls in the courtyard. Any other choice follows the pond from place to place.",
      ],
      press: () => stepFish(state, 1),
      step: (direction) => stepFish(state, direction),
    },
    {
      section: "Wallpaper",
      label: "Mood",
      value: choice(capitalize(state.config.wallpaper.mood)),
      description: [
        "The light and weather over the wallpaper.",
        "Auto follows your clock, fading through dawn and dusk. Day and night hold the light; rain keeps the clock's light and adds rain, or snow on the frozen pond.",
      ],
      press: () => stepMood(state, 1),
      step: (direction) => stepMood(state, direction),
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
