import assert from "node:assert/strict"
import { readFileSync } from "node:fs"
import type { CpuInfo } from "node:os"
import { test } from "node:test"
import {
  cpuUsage,
  createSystemSampler,
  parseDf,
  parseGpu,
  parseNetstat,
  parsePmset,
  parsePressure,
  parsePs,
  withCommands,
  parseSwap,
  parseVmStat,
} from "../../src/collectors/system.ts"

const fixture = (name: string) => readFileSync(new URL(`../fixtures/system/${name}.txt`, import.meta.url), "utf8")
const gib16 = 17179869184

test("parseVmStat splits memory like Activity Monitor", () => {
  assert.deepEqual(parseVmStat(fixture("vm_stat"), gib16), {
    total: gib16,
    app: 3346513920,
    wired: 2420244480,
    compressed: 7586349056,
    cached: 3109519360,
    used: 13353107456,
    free: 717242368,
  })
})

test("parseVmStat never reports negative free memory", () => {
  assert.equal(parseVmStat(fixture("vm_stat"), 1024).free, 0)
})

test("parseSwap reads megabytes", () => {
  assert.deepEqual(parseSwap(fixture("swapusage")), { used: 2067068355, total: 3221225472 })
})

test("parseNetstat sums link rows of non-loopback interfaces", () => {
  assert.deepEqual(parseNetstat(fixture("netstat")), { inBytes: 54522908029, outBytes: 5239082459 })
})

test("parsePmset reads the internal battery", () => {
  assert.deepEqual(parsePmset(fixture("pmset")), { percent: 75, charging: false })
  assert.deepEqual(parsePmset(" -InternalBattery-0 (id=1)\t84%; charging; 1:02 remaining present: true"), { percent: 84, charging: true })
  assert.equal(parsePmset("Now drawing from 'AC Power'\n"), null)
})

test("parsePs reads processes with their user and spaces in their names", () => {
  const processes = parsePs(fixture("ps"))
  assert.deepEqual(processes[0], { pid: 409, cpu: 45.7, rss: 72000 * 1024, user: "_windowserver", name: "WindowServer", command: "WindowServer" })
  assert.deepEqual(parsePs("  PID  %CPU    RSS USER COMM\n  12   1.5   2048 octo Google Chrome Helper\n"), [
    { pid: 12, cpu: 1.5, rss: 2048 * 1024, user: "octo", name: "Google Chrome Helper", command: "Google Chrome Helper" },
  ])
})

test("withCommands gives each process its full command line from a second ps", () => {
  const processes = parsePs("  PID  %CPU    RSS USER COMM\n  12   1.5   2048 octo node\n  13   0.0   10 root launchd\n")
  const args = "  PID ARGS\n   12 node src/main.ts --flag\n"
  assert.deepEqual(
    withCommands(processes, args).map((proc) => proc.command),
    ["node src/main.ts --flag", "launchd"],
  )
})

test("parseDf keeps the data volume and user volumes", () => {
  assert.deepEqual(parseDf(fixture("df")), {
    main: { mount: "/System/Volumes/Data", used: 381136980 * 1024, size: 482797652 * 1024 },
    user: [],
  })
  const withUsb = `${fixture("df")}/dev/disk9s1     1000      250       750    25%   1 2 0%   /Volumes/My Stick\n`
  assert.deepEqual(parseDf(withUsb).user.map((volume) => volume.mount), ["/Volumes/My Stick"])
  const plain = "Filesystem 1024-blocks Used Available Capacity iused ifree %iused Mounted on\n/dev/disk1s1 1000 400 600 40% 1 2 0% /\n"
  assert.deepEqual(parseDf(plain), { main: { mount: "/", used: 400 * 1024, size: 1000 * 1024 }, user: [] })
})

const cpu = (user: number, sys: number, idle: number): CpuInfo => ({
  model: "m",
  speed: 1,
  times: { user, nice: 0, sys, idle, irq: 0 },
})

test("cpuUsage compares two readings", () => {
  const usage = cpuUsage([cpu(100, 100, 800), cpu(0, 0, 1000)], [cpu(150, 150, 900), cpu(0, 0, 1200)])
  assert.deepEqual(usage, { total: 25, cores: [50, 0] })
})

test("the sampler reads slow-changing sources every 30 seconds", async () => {
  const calls: string[] = []
  let clock = 0
  const sampler = createSystemSampler({
    run: async (command, args) => {
      calls.push([command, ...args].join(" "))
      return ""
    },
    now: () => clock,
  })
  for (const at of [0, 2_000, 4_000, 31_000]) {
    clock = at
    await sampler.sample()
  }
  const count = (command: string) => calls.filter((call) => call.startsWith(command)).length
  assert.equal(count("vm_stat"), 4)
  assert.equal(count("netstat"), 4)
  assert.equal(count("ioreg"), 4)
  assert.equal(count("sysctl -n kern.memorystatus_vm_pressure_level"), 4)
  assert.equal(count("pmset"), 2)
  assert.equal(count("df"), 2)
  assert.equal(count("sysctl vm.swapusage"), 2)
})

test("parseGpu reads the accelerator's device utilization", () => {
  const ioreg = '+-o AGXAcceleratorG14X  <class AGXAcceleratorG14X>\n    "PerformanceStatistics" = {"Tiler Utilization %"=57,"Device Utilization %"=62,"Renderer Utilization %"=56}'
  assert.equal(parseGpu(ioreg), 62)
  assert.equal(parseGpu(""), null)
})

test("parsePressure maps the kernel's level to a name", () => {
  assert.equal(parsePressure("1\n"), "normal")
  assert.equal(parsePressure("2\n"), "warn")
  assert.equal(parsePressure("4\n"), "critical")
  assert.equal(parsePressure(""), null)
})

test("a sample carries gpu, memory pressure and uptime", async () => {
  const sampler = createSystemSampler({
    run: async (command, args) => {
      if (command === "ioreg") return '"Device Utilization %"=40'
      if (args.includes("kern.memorystatus_vm_pressure_level")) return "2"
      return ""
    },
    uptime: () => 3_600,
  })
  const sample = await sampler.sample()
  assert.equal(sample.gpu, 40)
  assert.equal(sample.pressure, "warn")
  assert.equal(sample.uptime, 3_600)
})
