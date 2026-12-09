import { spawn as spawnProcess, spawnSync } from "node:child_process"
import { createInterface } from "node:readline"
import type { Readable } from "node:stream"
import { fileURLToPath } from "node:url"

export type Temps = { cpu: { mean: number; max: number } | null; ssd: number | null; battery: number | null }

const plausible = (value: unknown): value is number => typeof value === "number" && Number.isFinite(value) && value > 0 && value <= 130

export function parseTempsLine(line: string): Temps | null {
  let raw: unknown
  try {
    raw = JSON.parse(line)
  } catch {
    return null
  }
  if (typeof raw !== "object" || raw === null || Array.isArray(raw)) return null
  const { cpu, ssd, battery } = raw as Record<string, unknown>
  const cpuRaw = typeof cpu === "object" && cpu !== null ? (cpu as Record<string, unknown>) : {}
  return {
    cpu: plausible(cpuRaw.mean) && plausible(cpuRaw.max) ? { mean: cpuRaw.mean, max: cpuRaw.max } : null,
    ssd: plausible(ssd) ? ssd : null,
    battery: plausible(battery) ? battery : null,
  }
}

type Run = (command: string, args: string[]) => { status: number | null }

/** `swift` exists on every Mac, but without the developer tools it opens an install dialog instead of running. */
export function canReadTemps(run: Run = (command, args) => spawnSync(command, args, { stdio: "ignore" }), platform = process.platform): boolean {
  return platform === "darwin" && run("xcode-select", ["-p"]).status === 0
}

type Helper = { stdout: Readable | null; kill(): unknown; on(event: "exit" | "error", listener: () => void): unknown }
type Options = {
  spawn?: (interval: number) => Helper
  now?: () => number
  schedule?: (run: () => void, ms: number) => unknown
}

export const helperPath = fileURLToPath(new URL("../../helpers/temps.swift", import.meta.url))
const retryAfterMs = 5 * 60_000

const spawnHelper = (interval: number): Helper => spawnProcess("swift", [helperPath, String(interval)], { stdio: ["ignore", "pipe", "ignore"] })

export function startTemps(intervalMs: number, onTemps: (temps: Temps | null) => void, options: Options = {}): { stop(): void } {
  const spawn = options.spawn ?? spawnHelper
  const now = options.now ?? Date.now
  const schedule = options.schedule ?? ((run, ms) => setTimeout(run, ms).unref())
  let child: Helper | null = null
  let stopped = false
  let startedAt = 0
  const start = () => {
    if (stopped) return
    startedAt = now()
    const helper = spawn(intervalMs)
    child = helper
    if (helper.stdout) {
      createInterface({ input: helper.stdout }).on("line", (line) => {
        const temps = parseTempsLine(line)
        if (temps) onTemps(temps)
      })
    }
    helper.on("error", () => {})
    helper.on("exit", () => {
      if (child !== helper || stopped) return
      child = null
      onTemps(null)
      schedule(start, Math.max(0, startedAt + retryAfterMs - now()))
    })
  }
  start()
  return {
    stop() {
      stopped = true
      child?.kill()
      child = null
    },
  }
}
