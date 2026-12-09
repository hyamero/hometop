export type TabId = "overview" | "system" | "ai"
export type TabSpec = {
  id: TabId
  label: string
  rows: readonly (readonly string[])[]
  drop: readonly string[]
}

export const tabs: readonly TabSpec[] = [
  { id: "overview", label: "Overview", rows: [["mac"], ["ai", "tokens"], ["github"]], drop: ["github", "tokens", "ai"] },
  { id: "system", label: "System", rows: [["cpu"], ["mem", "net"], ["disks", "proc"]], drop: ["disks", "net", "mem", "proc"] },
  { id: "ai", label: "AI", rows: [["limits", "chart"], ["models"]], drop: ["chart", "models"] },
]

export function boxIds(tab: number): string[] {
  return tabs[tab]?.rows.flat() ?? []
}
