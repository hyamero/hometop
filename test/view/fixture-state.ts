import type { Calendar, CalendarDay, Level } from "../../src/collectors/github.ts"
import type { SystemSample } from "../../src/collectors/system.ts"
import { dayOffset, localDay } from "../../src/core/time.ts"
import type { RollupEntry, ToolId } from "../../src/core/types.ts"
import { initialState, type State } from "../../src/state.ts"

export const fixtureNow = new Date(2026, 11, 9, 18, 42).getTime()
const gib = 1024 ** 3
const minute = 60_000

const wave = (index: number, period: number, low: number, high: number) =>
  low + ((Math.sin(index / period) + 1) / 2) * (high - low)

function sample(): SystemSample {
  const data = { mount: "/System/Volumes/Data", used: 300 * gib, size: 494 * gib }
  return {
    at: fixtureNow,
    cpuTotal: 23,
    cpuCores: [41, 33, 27, 18, 12, 9, 25, 30, 14, 21],
    memory: {
      total: 32 * gib,
      used: 14.2 * gib,
      app: 6.1 * gib,
      wired: 3.4 * gib,
      compressed: 4.7 * gib,
      cached: 9.3 * gib,
      free: 8.5 * gib,
      swapUsed: 1.5 * gib,
      swapTotal: 3 * gib,
    },
    disk: data,
    volumes: [data, { mount: "/Volumes/Backup", used: 700 * gib, size: 1000 * gib }],
    netIn: 1.2 * 1024 * 1024,
    netOut: 80 * 1024,
    battery: { percent: 84, charging: false },
    gpu: 62,
    pressure: "normal",
    uptime: 7 * 86_400 + 4 * 3_600 + 12 * 60,
  }
}

function entries(): RollupEntry[] {
  const today = localDay(fixtureNow)
  const rows: RollupEntry[] = []
  const push = (day: string, tool: ToolId, model: string, scale: number) =>
    rows.push({
      day,
      tool,
      model,
      input: Math.round(20_000 * scale),
      output: Math.round(30_000 * scale),
      cacheWrite: Math.round(150_000 * scale),
      cacheRead: Math.round(1_000_000 * scale),
      reasoning: Math.round(8_000 * scale),
    })
  for (let back = 0; back < 30; back++) {
    const day = dayOffset(today, -back)
    push(day, "claude", "claude-opus-5-5", 1 + (back % 4) * 0.5)
    if (back % 3 === 0) push(day, "claude", "claude-sonnet-5-5", 0.4)
    if (back % 2 === 0) push(day, "codex", "gpt-6.2-sol", 0.3)
  }
  return rows
}

function calendar(): Calendar {
  const today = localDay(fixtureNow)
  const weekday = new Date(fixtureNow).getDay()
  const start = dayOffset(today, -(52 * 7 + weekday))
  const days: CalendarDay[] = []
  let total = 0
  for (let index = 0; dayOffset(start, index) <= today; index++) {
    const count = (index * 7) % 11 < 4 ? 0 : (index * 13) % 9
    const level = (count === 0 ? 0 : Math.min(4, Math.ceil(count / 2))) as Level
    total += count
    days.push({ date: dayOffset(start, index), count, level })
  }
  return { login: "octo", total, days }
}

export function fixtureState(): State {
  const state = initialState(fixtureNow)
  state.system = sample()
  state.cpuHistory = Array.from({ length: 120 }, (_, index) => wave(index, 6, 8, 60))
  state.gpuHistory = Array.from({ length: 120 }, (_, index) => wave(index, 11, 20, 75))
  state.memHistory = Array.from({ length: 120 }, (_, index) => wave(index, 20, 40, 48))
  state.netHistory = Array.from({ length: 120 }, (_, index) => ({
    in: wave(index, 9, 0, 2_000_000),
    out: wave(index, 5, 0, 300_000),
  }))
  state.processes = [
    { pid: 409, cpu: 45.7, rss: 72_000 * 1024, user: "_windowserver", name: "WindowServer", command: "/System/Library/PrivateFrameworks/SkyLight.framework/Resources/WindowServer -daemon" },
    { pid: 13613, cpu: 22.1, rss: 128_688 * 1024, user: "octo", name: "Rex", command: "/Applications/Rex.app/Contents/MacOS/Rex" },
    { pid: 56121, cpu: 15.5, rss: 74_384 * 1024, user: "octo", name: "node", command: "node src/main.ts" },
    { pid: 565, cpu: 11.8, rss: 22_464 * 1024, user: "_coreaudiod", name: "coreaudiod", command: "/usr/sbin/coreaudiod" },
    { pid: 901, cpu: 6.2, rss: 2_400_000 * 1024, user: "octo", name: "Google Chrome Helper", command: "/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Helper --type=renderer" },
    { pid: 902, cpu: 3.1, rss: 512_000 * 1024, user: "octo", name: "Code Helper", command: "/Applications/Visual Studio Code.app/Contents/Frameworks/Code Helper --type=utility" },
    { pid: 903, cpu: 1.4, rss: 96_000 * 1024, user: "octo", name: "Finder", command: "/System/Library/CoreServices/Finder.app/Contents/MacOS/Finder" },
    { pid: 904, cpu: 0.6, rss: 48_000 * 1024, user: "octo", name: "Dock", command: "/System/Library/CoreServices/Dock.app/Contents/MacOS/Dock" },
  ]
  state.detected = ["claude", "codex", "copilot"]
  state.limits = {
    claude: {
      value: {
        plan: "max",
        windows: [
          { id: "5h", label: "5h", usedPercent: 5, resetsAt: fixtureNow + 133 * minute },
          { id: "week", label: "week", usedPercent: 53, resetsAt: new Date(2026, 11, 11, 1, 0).getTime() },
          { id: "week-fable", label: "week Fable", usedPercent: 0, resetsAt: new Date(2026, 11, 11, 1, 0).getTime() },
        ],
        notes: [],
      },
      error: null,
      at: fixtureNow,
    },
    codex: {
      value: {
        plan: "plus",
        windows: [
          { id: "5h", label: "5h", usedPercent: 31, resetsAt: fixtureNow + 242 * minute },
          { id: "week", label: "week", usedPercent: 12, resetsAt: new Date(2026, 11, 14, 9, 0).getTime() },
        ],
        notes: ["2 banked resets"],
      },
      error: null,
      at: fixtureNow,
    },
    copilot: {
      value: {
        plan: "individual",
        windows: [{ id: "chat", label: "chat", usedPercent: 12, resetsAt: new Date(2027, 0, 1).getTime() }],
        notes: [],
      },
      error: null,
      at: fixtureNow,
    },
  }
  state.usage = {
    entries: entries(),
    lastActivity: { claude: fixtureNow - 5 * minute, codex: fixtureNow - 90 * minute },
    codexLimits: null,
  }
  state.github = { calendar: calendar(), at: fixtureNow - 2 * minute, error: null }
  return state
}
