import { type CpuInfo, cpus, totalmem, uptime as osUptime } from "node:os"
import { runCommand } from "../core/exec.ts"

export type Memory = {
  total: number
  used: number
  app: number
  wired: number
  compressed: number
  cached: number
  free: number
  swapUsed: number
  swapTotal: number
}
export type Volume = { mount: string; used: number; size: number }
export type Battery = { percent: number; charging: boolean } | null
export type Proc = { pid: number; cpu: number; rss: number; user: string; name: string; command: string }
export type Pressure = "normal" | "warn" | "critical"
export type SystemSample = {
  at: number
  cpuTotal: number
  cpuCores: number[]
  memory: Memory
  disk: Volume
  volumes: Volume[]
  netIn: number
  netOut: number
  battery: Battery
  gpu: number | null
  pressure: Pressure | null
  uptime: number
}

export const dataVolume = "/System/Volumes/Data"

function vmStatPages(text: string): Map<string, number> {
  const pages = new Map<string, number>()
  for (const match of text.matchAll(/^"?([^":\n]+)"?:\s+(\d+)\.?$/gm)) pages.set(match[1] ?? "", Number(match[2]))
  return pages
}

/** Splits memory into Activity Monitor's categories, which vm_stat does not report directly. */
export function parseVmStat(text: string, total: number): Omit<Memory, "swapUsed" | "swapTotal"> {
  const pageSize = Number(text.match(/page size of (\d+) bytes/)?.[1] ?? 4096)
  const pages = vmStatPages(text)
  const bytes = (name: string) => (pages.get(name) ?? 0) * pageSize
  const app = bytes("Anonymous pages") - bytes("Pages purgeable")
  const wired = bytes("Pages wired down")
  const compressed = bytes("Pages occupied by compressor")
  const cached = bytes("File-backed pages") + bytes("Pages purgeable")
  const used = app + wired + compressed
  return { total, used, app, wired, compressed, cached, free: Math.max(0, total - used - cached) }
}

const megabytes = 1024 * 1024

export function parseSwap(text: string): { used: number; total: number } {
  const value = (name: string) => Number(text.match(new RegExp(`${name} = ([\\d.]+)M`))?.[1] ?? 0)
  return { used: Math.round(value("used") * megabytes), total: Math.round(value("total") * megabytes) }
}

/** `netstat -ib` rows without an address have fewer columns, so byte counters are read from the right. */
const inBytesFromRight = 5
const outBytesFromRight = 2

export function parseNetstat(text: string): { inBytes: number; outBytes: number } {
  const seen = new Set<string>()
  let inBytes = 0
  let outBytes = 0
  for (const line of text.split("\n")) {
    if (!line.includes("<Link#")) continue
    const fields = line.trim().split(/\s+/)
    const name = (fields[0] ?? "").replace(/\*$/, "")
    if (name.startsWith("lo") || seen.has(name)) continue
    seen.add(name)
    inBytes += Number(fields.at(-inBytesFromRight) ?? 0)
    outBytes += Number(fields.at(-outBytesFromRight) ?? 0)
  }
  return { inBytes, outBytes }
}

export function parsePmset(text: string): Battery {
  const match = text.match(/InternalBattery[^\n]*?(\d+)%;\s*([^;]+);/)
  if (!match) return null
  return { percent: Number(match[1]), charging: match[2]?.trim() === "charging" }
}

export function parsePs(text: string): Proc[] {
  const processes: Proc[] = []
  for (const match of text.matchAll(/^\s*(\d+)\s+([\d.]+)\s+(\d+)\s+(\S+)\s+(.+)$/gm)) {
    const name = match[5] ?? ""
    processes.push({ pid: Number(match[1]), cpu: Number(match[2]), rss: Number(match[3]) * 1024, user: match[4] ?? "", name, command: name })
  }
  return processes
}

/** `ps -o args` prints the whole command line, which can hold spaces anywhere, so it comes from a call of its own. */
export function withCommands(processes: Proc[], args: string): Proc[] {
  const commands = new Map<number, string>()
  for (const match of args.matchAll(/^\s*(\d+)\s+(.+)$/gm)) commands.set(Number(match[1]), match[2] ?? "")
  return processes.map((proc) => ({ ...proc, command: commands.get(proc.pid) ?? proc.name }))
}

export function parseGpu(text: string): number | null {
  const match = text.match(/"Device Utilization %"=(\d+)/)
  return match ? Number(match[1]) : null
}

const pressureLevels: Record<string, Pressure> = { "1": "normal", "2": "warn", "4": "critical" }

export function parsePressure(text: string): Pressure | null {
  return pressureLevels[text.trim()] ?? null
}

function isUserVolume(mount: string): boolean {
  return mount.startsWith("/Volumes/") && mount !== "/Volumes/Recovery"
}

export type Disks = { main: Volume | null; user: Volume[] }

/** On APFS the sealed `/` is tiny, so the data volume stands in for the main disk. */
export function parseDf(text: string): Disks {
  const all: Volume[] = []
  for (const match of text.matchAll(/^.+?\s+(\d+)\s+(\d+)\s+\d+\s+\d+%\s+\d+\s+\d+\s+\d+%\s+(\/.*)$/gm)) {
    all.push({ mount: match[3] ?? "", used: Number(match[2]) * 1024, size: Number(match[1]) * 1024 })
  }
  const main = all.find((volume) => volume.mount === dataVolume) ?? all.find((volume) => volume.mount === "/") ?? null
  return { main, user: all.filter((volume) => isUserVolume(volume.mount)) }
}

function busyAndTotal(info: CpuInfo): { busy: number; total: number } {
  const { user, nice, sys, irq, idle } = info.times
  const busy = user + nice + sys + irq
  return { busy, total: busy + idle }
}

export function cpuUsage(prev: CpuInfo[], next: CpuInfo[]): { total: number; cores: number[] } {
  let busySum = 0
  let totalSum = 0
  const cores = next.map((info, index) => {
    const before = prev[index]
    if (!before) return 0
    const a = busyAndTotal(before)
    const b = busyAndTotal(info)
    const busy = b.busy - a.busy
    const total = b.total - a.total
    busySum += busy
    totalSum += total
    return total > 0 ? (busy / total) * 100 : 0
  })
  return { total: totalSum > 0 ? (busySum / totalSum) * 100 : 0, cores }
}

async function outputOrEmpty(command: string, args: string[]): Promise<string> {
  try {
    return await runCommand(command, args, 5_000)
  } catch {
    return ""
  }
}

type Run = (command: string, args: string[]) => Promise<string>
type SamplerOptions = { run?: Run; now?: () => number; uptime?: () => number }
type SlowSources = { at: number; swap: string; pmset: string; df: string }

const slowSourcesEveryMs = 30_000

export function createSystemSampler({ run = outputOrEmpty, now = Date.now, uptime = osUptime }: SamplerOptions = {}): {
  sample(): Promise<SystemSample>
  processes(): Promise<Proc[]>
} {
  let previousCpus = cpus()
  let previousNet: { at: number; inBytes: number; outBytes: number } | null = null
  let slow: SlowSources | null = null

  async function slowSources(): Promise<SlowSources> {
    if (slow && now() - slow.at < slowSourcesEveryMs) return slow
    const [swap, pmset, df] = await Promise.all([run("sysctl", ["vm.swapusage"]), run("pmset", ["-g", "batt"]), run("df", ["-kl"])])
    slow = { at: now(), swap, pmset, df }
    return slow
  }

  return {
    async sample() {
      const [vmStat, netstat, ioreg, pressure, { swap, pmset, df }] = await Promise.all([
        run("vm_stat", []),
        run("netstat", ["-ibn"]),
        run("ioreg", ["-r", "-d", "1", "-c", "IOAccelerator"]),
        run("sysctl", ["-n", "kern.memorystatus_vm_pressure_level"]),
        slowSources(),
      ])
      const at = now()
      const currentCpus = cpus()
      const usage = cpuUsage(previousCpus, currentCpus)
      previousCpus = currentCpus
      const net = parseNetstat(netstat)
      const seconds = previousNet ? (at - previousNet.at) / 1000 : 0
      const rate = (now: number, before: number | undefined) =>
        seconds > 0 && before !== undefined ? Math.max(0, (now - before) / seconds) : 0
      const netIn = rate(net.inBytes, previousNet?.inBytes)
      const netOut = rate(net.outBytes, previousNet?.outBytes)
      previousNet = { at, ...net }
      const swapUsage = parseSwap(swap)
      const disks = parseDf(df)
      return {
        at,
        cpuTotal: usage.total,
        cpuCores: usage.cores,
        memory: { ...parseVmStat(vmStat, totalmem()), swapUsed: swapUsage.used, swapTotal: swapUsage.total },
        disk: disks.main ?? { mount: "/", used: 0, size: 0 },
        volumes: disks.main ? [disks.main, ...disks.user] : disks.user,
        netIn,
        netOut,
        battery: parsePmset(pmset),
        gpu: parseGpu(ioreg),
        pressure: parsePressure(pressure),
        uptime: uptime(),
      }
    },
    async processes() {
      const [list, args] = await Promise.all([run("ps", ["-Aceo", "pid,pcpu,rss,user,comm", "-r"]), run("ps", ["-Aeo", "pid,args"])])
      return withCommands(parsePs(list), args)
    },
  }
}
