export type Poller = { start(): void; stop(): void; now(): void }

export function createPoller(options: {
  run: () => Promise<void>
  delay: () => number
  maxBackoffMs?: number
}): Poller {
  const { run, delay, maxBackoffMs = 600_000 } = options
  let timer: ReturnType<typeof setTimeout> | undefined
  let inFlight = false
  let running = false
  let failures = 0

  const schedule = (ms: number) => {
    clearTimeout(timer)
    if (running) timer = setTimeout(tick, ms)
  }

  const nextDelay = () => {
    const base = delay()
    if (failures === 0) return base
    return Math.min(base * 2 ** (failures - 1), maxBackoffMs)
  }

  async function tick() {
    if (inFlight || !running) return
    inFlight = true
    clearTimeout(timer)
    try {
      await run()
      failures = 0
    } catch {
      failures++
    } finally {
      inFlight = false
    }
    schedule(nextDelay())
  }

  return {
    start() {
      running = true
      void tick()
    },
    stop() {
      running = false
      clearTimeout(timer)
    },
    now() {
      void tick()
    },
  }
}
