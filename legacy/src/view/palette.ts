import type { Frame } from "tui"
import type { Tone } from "../core/format.ts"
import type { ToolId } from "../core/types.ts"

export const BACKGROUND = 0x000000
export const PANEL = 0x0a0a0a
export const RAISED = 0x1f1f1f
const TAB_ACTIVE = 0x2e2e2e
export const WHITE = 0xffffff
export const TEXT = 0xededed
export const MUTED = 0xa1a1a1
export const FAINT = 0x6e6e6e
export const BLUE = 0x52a8ff
export const TEAL = 0x0ac7b4
export const GREEN = 0x62c073
export const AMBER = 0xffb224
export const RED = 0xff6166
export const PURPLE = 0xbf7af0
export const PINK = 0xf75f8f
export const HOTKEY = 0x39d353

export const contributionGreens = [0x161b22, 0x0e4429, 0x006d32, 0x26a641, 0x39d353] as const

export const toolColors: Record<ToolId, number> = {
  claude: AMBER,
  codex: BLUE,
  opencode: TEAL,
  gemini: PURPLE,
  copilot: PINK,
}

export const toneColors: Record<Tone, number> = { ok: GREEN, warn: AMBER, danger: RED }

function hex(color: number) {
  return `#${color.toString(16).padStart(6, "0")}` as `#${string}`
}

const inkIds = new WeakMap<object, Map<string, number>>()

export function ink(frame: Frame, fg: number, bg: number, bold = false, strikethrough = false): number {
  let ids = inkIds.get(frame.styles)
  if (!ids) {
    ids = new Map()
    inkIds.set(frame.styles, ids)
  }
  const key = `${fg}:${bg}:${bold ? 1 : 0}${strikethrough ? 1 : 0}`
  let id = ids.get(key)
  if (id === undefined) {
    id = frame.styles.style({ fg: hex(fg), bg: hex(bg), bold, strikethrough })
    ids.set(key, id)
  }
  return id
}

export function makeInks(frame: Frame) {
  return {
    plain: ink(frame, TEXT, PANEL),
    bold: ink(frame, WHITE, PANEL, true),
    muted: ink(frame, MUTED, PANEL),
    faint: ink(frame, FAINT, PANEL),
    border: ink(frame, 0x2c2c2c, PANEL),
    green: ink(frame, GREEN, PANEL),
    amber: ink(frame, AMBER, PANEL),
    red: ink(frame, RED, PANEL),
    blue: ink(frame, BLUE, PANEL),
    teal: ink(frame, TEAL, PANEL),
    track: ink(frame, 0x2e2e2e, PANEL),
    tab: ink(frame, MUTED, BACKGROUND),
    tabActive: ink(frame, WHITE, TAB_ACTIVE, true),
    tabUnderline: ink(frame, HOTKEY, BACKGROUND),
    tabHotkey: ink(frame, HOTKEY, BACKGROUND, true),
    tabActiveHotkey: ink(frame, HOTKEY, TAB_ACTIVE, true),
    hotkey: ink(frame, HOTKEY, PANEL, true),
    menuBorder: ink(frame, HOTKEY, PANEL),
    selected: ink(frame, WHITE, RAISED, true),
    selectedHotkey: ink(frame, HOTKEY, RAISED, true),
    hintKey: ink(frame, HOTKEY, BACKGROUND, true),
    hintText: ink(frame, MUTED, BACKGROUND),
    hintDim: ink(frame, FAINT, BACKGROUND),
    hintStruck: ink(frame, FAINT, BACKGROUND, false, true),
    title: ink(frame, WHITE, BACKGROUND, true),
    clock: ink(frame, MUTED, BACKGROUND),
    screen: ink(frame, TEXT, BACKGROUND),
    tipText: ink(frame, TEXT, RAISED),
    tipBold: ink(frame, WHITE, RAISED, true),
    tipMuted: ink(frame, MUTED, RAISED),
    tipBorder: ink(frame, 0x3d3d3d, RAISED),
  }
}

export type Inks = ReturnType<typeof makeInks>

const inksByStyles = new WeakMap<object, Inks>()

export function inksFor(frame: Frame): Inks {
  let inks = inksByStyles.get(frame.styles)
  if (!inks) {
    inks = makeInks(frame)
    inksByStyles.set(frame.styles, inks)
  }
  return inks
}

export function colorInk(frame: Frame, color: number): number {
  return ink(frame, color, PANEL)
}
