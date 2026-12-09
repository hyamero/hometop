import type { Rect } from "tui"

type Target = { rect: Rect; action: () => void }

let targets: Target[] = []

export function beginClicks(): void {
  targets = []
}

export function onClick(rect: Rect, action: () => void): void {
  targets.push({ rect, action })
}

export function clickAt(x: number, y: number): boolean {
  const hit = targets.findLast(({ rect }) => x >= rect.x && x < rect.x + rect.columns && y >= rect.y && y < rect.y + rect.rows)
  hit?.action()
  return hit !== undefined
}
