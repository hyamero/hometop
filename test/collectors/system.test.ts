import assert from "node:assert/strict"
import { readFileSync } from "node:fs"
import type { CpuInfo } from "node:os"
import { test } from "node:test"
import { cpuUsage, createSystemSampler, parseDf, parseNetstat, parsePmset, parsePs, parseSwap, parseVmStat } from "../../src/collectors/system.ts"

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

test("parsePs reads processes with spaces in their names", () => {
  const processes = parsePs(fixture("ps"))
  assert.deepEqual(processes[0], { pid: 409, cpu: 45.7, rss: 72000 * 1024, name: "WindowServer" })
  assert.deepEqual(parsePs("  PID  %CPU    RSS COMM\n  12   1.5   2048 Google Chrome Helper\n"), [
    { pid: 12, cpu: 1.5, rss: 2048 * 1024, name: "Google Chrome Helper" },
  ])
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
    run: async (command) => {
      calls.push(command)
      return ""
    },
    now: () => clock,
  })
  for (const at of [0, 2_000, 4_000, 31_000]) {
    clock = at
    await sampler.sample()
  }
  const count = (command: string) => calls.filter((call) => call === command).length
  assert.equal(count("vm_stat"), 4)
  assert.equal(count("netstat"), 4)
  assert.equal(count("pmset"), 2)
  assert.equal(count("df"), 2)
  assert.equal(count("sysctl"), 2)
})
