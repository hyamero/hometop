export type Touch = { x: number; y: number; age: number }

export type Touches = {
  add(x: number, y: number): void
  /** The touches still playing out at `seconds`, each with its age in seconds. A new touch starts at the first call after it. */
  at(seconds: number): Touch[]
  readonly busy: boolean
}

/** Clicks on a scene, kept for `lifetime` seconds of the scene's own clock so they play out on its time. */
export function createTouches(lifetime: number, limit = 6): Touches {
  let pending: { x: number; y: number }[] = []
  let started: { x: number; y: number; at: number }[] = []
  let now = 0
  return {
    add: (x, y) => {
      pending.push({ x, y })
      if (pending.length > limit) pending = pending.slice(-limit)
    },
    at: (seconds) => {
      now = seconds
      started = [...started.filter((touch) => seconds - touch.at < lifetime && seconds >= touch.at), ...pending.map((touch) => ({ ...touch, at: seconds }))].slice(-limit)
      pending = []
      return started.map((touch) => ({ x: touch.x, y: touch.y, age: seconds - touch.at }))
    },
    get busy() {
      return pending.length > 0 || started.some((touch) => now - touch.at < lifetime)
    },
  }
}
