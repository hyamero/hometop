import { createTestApp } from "tui"
import { handleKey, type State } from "../../src/state.ts"
import { drawApp } from "../../src/view/root.ts"

export function open(state: State, columns = 80, rows = 24) {
  return createTestApp({
    columns,
    rows,
    mouse: true,
    view: (frame) => drawApp(frame, state),
    keys: (key) => handleKey(state, key),
  })
}

export const screenText = (app: ReturnType<typeof open>) => app.screen().join("\n")

type Pointable = { input: (data: string) => void }

export function hover(app: Pointable, x: number, y: number): void {
  app.input(`\x1b[<35;${x + 1};${y + 1}M`)
}
