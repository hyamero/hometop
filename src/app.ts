import { type Key, matchesShortcut, runApp } from "tui"
import { fetchCalendar, loadCalendarCache, saveCalendarCache } from "./collectors/github.ts"
import { createSystemSampler } from "./collectors/system.ts"
import { canReadTemps, startTemps } from "./collectors/temps.ts"
import { configPath, defaultConfig, loadConfig, saveConfig, wallpapersDir } from "./core/config.ts"
import { cacheDir, currentEnv, type Env } from "./core/paths.ts"
import { createPoller, type Poller } from "./core/poller.ts"
import type { Limits, ToolId } from "./core/types.ts"
import { startUsageWorker, type WorkerMessage } from "./logs/client.ts"
import { detectTools, providers } from "./providers/index.ts"
import type { Provider } from "./providers/types.ts"
import { handleKey, hiddenBoxes, historyLength, initialState, recordProcesses, showsTemps } from "./state.ts"
import { drawApp } from "./view/root.ts"
import { invalidateStill, requestWallpaperFrame } from "./view/still.ts"
import { wallpaperBusy, wallpaperDelayMs, wallpaperFps, wallpaperIdle, wallpaperShown } from "./view/wallpaper.ts"
import { guardScene, loadCustomScenes } from "./wallpaper/custom.ts"
import { setCustomScenes } from "./wallpaper/scenes.ts"

const githubEveryMs = 600_000
const activeProbeMs = 60_000
const idleProbeMs = 600_000
const afterResetMs = 5_000

const env = currentEnv()
const settingsPath = configPath(env)
const owner = { override: env.vars.HOMETOP_NAME ?? null, account: env.vars.USER ?? "" }
const tempsReadable = canReadTemps()
const state = initialState(Date.now(), owner, loadConfig(settingsPath, defaultConfig()))
state.tempsReadable = tempsReadable
state.detected = detectTools(env)

const app = runApp({ mouse: true, view: (frame) => drawApp(frame, state), keys: onKey })

function redraw() {
  invalidateStill()
  state.now = Date.now()
  app.redraw()
}

const errorText = (error: unknown) => (error instanceof Error ? error.message : String(error))

function pushHistory<T>(history: T[], value: T) {
  history.push(value)
  if (history.length > historyLength) history.splice(0, history.length - historyLength)
}

function systemPoller(): Poller {
  const sampler = createSystemSampler()
  return createPoller({
    delay: () => state.config.intervalMs,
    run: async () => {
      const sample = await sampler.sample()
      state.system = sample
      pushHistory(state.cpuHistory, sample.cpuTotal)
      if (sample.gpu !== null) pushHistory(state.gpuHistory, sample.gpu)
      pushHistory(state.memHistory, sample.memory.total > 0 ? (sample.memory.used / sample.memory.total) * 100 : 0)
      pushHistory(state.netHistory, { in: sample.netIn, out: sample.netOut })
      if (state.tab === 1 && !hiddenBoxes(state).has("proc")) recordProcesses(state, await sampler.processes())
      redraw()
    },
  })
}

function earliestReset(limits: Limits | null | undefined, now: number): number | null {
  const upcoming = (limits?.windows ?? []).map((window) => window.resetsAt).filter((at): at is number => at !== null && at > now)
  return upcoming.length > 0 ? Math.min(...upcoming) : null
}

type LimitProbe = { tool: ToolId; poller: Poller; lastProbeAt: () => number }

function limitPoller(provider: Provider & { limits: NonNullable<Provider["limits"]> }, env: Env): LimitProbe {
  const { probe, pace } = provider.limits
  let lastProbeAt = 0
  const delay = () => {
    const now = Date.now()
    const base =
      pace === "activity" ? ((state.usage?.lastActivity[provider.id] ?? 0) > lastProbeAt ? activeProbeMs : idleProbeMs) : pace
    const reset = earliestReset(state.limits[provider.id]?.value, now)
    return reset === null ? base : Math.max(afterResetMs, Math.min(base, reset - now + afterResetMs))
  }
  const poller = createPoller({
    delay,
    run: async () => {
      if (state.config.untickedTools.includes(provider.id)) return
      lastProbeAt = Date.now()
      try {
        state.limits[provider.id] = { value: await probe(env), error: null, at: Date.now() }
      } catch (error) {
        const previous = state.limits[provider.id]?.value ?? null
        state.limits[provider.id] = { value: previous, error: errorText(error), at: Date.now() }
        throw error
      } finally {
        redraw()
      }
    },
  })
  return { tool: provider.id, poller, lastProbeAt: () => lastProbeAt }
}

function githubPoller(): Poller {
  const dir = cacheDir(env)
  const cached = loadCalendarCache(dir)
  if (cached) state.github = { calendar: cached.calendar, at: cached.at, error: null }
  return createPoller({
    delay: () => githubEveryMs,
    run: async () => {
      try {
        const calendar = await fetchCalendar()
        state.github = { calendar, at: Date.now(), error: null }
        saveCalendarCache(dir, { at: state.github.at, calendar })
      } catch (error) {
        state.github = { ...state.github, error: errorText(error) }
        throw error
      } finally {
        redraw()
      }
    },
  })
}

const limitProbes = providers
  .filter((provider): provider is Provider & { limits: NonNullable<Provider["limits"]> } => Boolean(provider.limits))
  .filter((provider) => state.detected.includes(provider.id))
  .map((provider) => limitPoller(provider, env))

function onUsage(message: WorkerMessage) {
  if (message.type === "progress") state.indexing = { done: message.done, total: message.total }
  if (message.type === "error") {
    state.usageError = message.message
    state.indexing = null
  }
  if (message.type === "usage") {
    const { entries, lastActivity, codexLimits } = message
    state.usage = { entries, lastActivity, codexLimits }
    state.indexing = null
    if (entries.length > 0) state.usageError = null
    for (const probe of limitProbes) {
      const active = (lastActivity[probe.tool] ?? 0) > probe.lastProbeAt()
      if (active && Date.now() - probe.lastProbeAt() >= activeProbeMs) probe.poller.now()
    }
  }
  redraw()
}

const pollers = [systemPoller(), githubPoller(), ...limitProbes.map((probe) => probe.poller)]
const worker = startUsageWorker(env, onUsage)
for (const poller of pollers) poller.start()

let temps: { stop(): void } | null = null
function syncTemps() {
  temps?.stop()
  temps = null
  state.temps = null
  if (!showsTemps(state) || !tempsReadable) return
  temps = startTemps(state.config.intervalMs, (reading) => {
    state.temps = reading
    redraw()
  })
}
syncTemps()

let clockTimer: ReturnType<typeof setTimeout> | undefined
function tickClock() {
  redraw()
  clockTimer = setTimeout(tickClock, 60_000 - (Date.now() % 60_000) + 50)
}
tickClock()

const wallpaperFailures = new Map<string, string>()
let latestScan = 0
async function scanWallpapers() {
  const scan = ++latestScan
  const scenes = await loadCustomScenes(wallpapersDir(env))
  if (scan !== latestScan) return
  setCustomScenes(scenes.map((scene) => guardScene(scene, { failures: wallpaperFailures })))
  redraw()
}
void scanWallpapers()

let wallpaperTimer: NodeJS.Timeout | undefined
let inputAt = Date.now()
function tickWallpaper() {
  if (wallpaperShown()) {
    state.now = Date.now()
    requestWallpaperFrame()
    app.redraw()
  }
  wallpaperTimer = setTimeout(tickWallpaper, wallpaperDelayMs({ idleMs: Date.now() - inputAt, busy: wallpaperBusy(), calm: wallpaperFps() }))
}
tickWallpaper()

async function quit() {
  clearTimeout(wallpaperTimer)
  for (const poller of pollers) poller.stop()
  temps?.stop()
  clearTimeout(clockTimer)
  await worker.stop()
  app.exit(0)
}

function saveSettings() {
  try {
    saveConfig(settingsPath, state.config)
  } catch {
    // An unwritable config directory only costs the settings their persistence.
  }
}

function onKey(key: Key): boolean {
  invalidateStill()
  const wasIdle = wallpaperIdle(Date.now() - inputAt)
  inputAt = Date.now()
  if (wasIdle) {
    clearTimeout(wallpaperTimer)
    tickWallpaper()
  }
  if (matchesShortcut(key, "q") || matchesShortcut(key, "ctrl+c")) {
    void quit()
    return true
  }
  const previousTab = state.tab
  const previousPage = state.menu?.page
  const previousConfig = JSON.stringify(state.config)
  const { untickedTools: previouslyUnticked, temps: hadTemps, intervalMs: previousInterval } = state.config
  const handled = handleKey(state, key)
  if (state.quitting) void quit()
  if (state.tab !== previousTab) pollers[0]?.now()
  if (state.menu?.page === "options" && previousPage !== "options") void scanWallpapers()
  if (JSON.stringify(state.config) !== previousConfig) {
    saveSettings()
    const reticked = previouslyUnticked.filter((tool) => !state.config.untickedTools.includes(tool))
    for (const probe of limitProbes) if (reticked.includes(probe.tool)) probe.poller.now()
    if (state.config.temps !== hadTemps || state.config.intervalMs !== previousInterval) syncTemps()
  }
  return handled
}
