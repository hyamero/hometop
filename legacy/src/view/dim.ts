import type { Frame, Styles } from "tui"
import { BACKGROUND, FAINT, MUTED, TEXT } from "./palette.ts"
import { mix } from "../core/color.ts"

const PACKED = 0x80000000
const RGB = 0x1000000
const DEFAULT_COLOR = -1

const unpack = (value: number) => {
  const channel = (shift: number) => {
    const level = (value >> shift) & 0x1f
    return (level << 3) | (level >> 2)
  }
  return (channel(10) << 16) | (channel(5) << 8) | channel(0)
}

function colorOf(value: number | undefined, fallback: number): number {
  if (value === undefined || value === DEFAULT_COLOR) return fallback
  if (value & RGB) return value & 0xffffff
  return value < 8 ? FAINT : MUTED
}

/** tui keeps a style's colours either packed into the id itself or in its style tables. */
export function styleColors(styles: Styles, id: number): { fg: number; bg: number } {
  if ((id & PACKED) !== 0) return { fg: unpack((id >>> 15) & 0x7fff), bg: unpack(id & 0x7fff) }
  return { fg: colorOf(styles.foregrounds[id], TEXT), bg: colorOf(styles.backgrounds[id], BACKGROUND) }
}

export function dimScreen(frame: Frame, share: number): void {
  const { styles } = frame
  const cellStyles = frame.cells.styles
  for (let at = 0; at < cellStyles.length; at++) {
    const { fg, bg } = styleColors(styles, cellStyles[at] ?? 0)
    cellStyles[at] = styles.rgb(mix(fg, BACKGROUND, share), mix(bg, BACKGROUND, share))
  }
}
