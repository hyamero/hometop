export type TabId = "overview" | "system" | "ai"
export type TabSpec = {
  id: TabId
  label: string
  rows: readonly (readonly string[])[]
  drop: readonly string[]
  /** The wallpaper fills leftover rows above this box, or at the end when it is null or hidden. */
  wallpaperBefore: string | null
}

export const tabs: readonly TabSpec[] = [
  { id: "overview", label: "Overview", rows: [["mac"], ["ai", "tokens"], ["github"]], drop: ["github", "tokens", "ai"], wallpaperBefore: "github" },
  { id: "system", label: "System", rows: [["cpu"], ["mem", "net"], ["disks", "proc"]], drop: ["disks", "net", "mem", "proc"], wallpaperBefore: null },
  { id: "ai", label: "AI", rows: [["limits", "chart"], ["models"]], drop: ["chart", "models"], wallpaperBefore: null },
]

/** Numbered after a tab's own boxes, so its number hides and shows it like any other box. */
export const wallpaperBox = "wallpaper"

export function boxIds(tab: number): string[] {
  return [...(tabs[tab]?.rows.flat() ?? []), wallpaperBox]
}
