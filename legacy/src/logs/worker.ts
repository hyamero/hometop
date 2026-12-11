import { parentPort, workerData } from "node:worker_threads"
import { cacheDir, type Env } from "../core/paths.ts"
import { loadCache, saveCache } from "./cache.ts"
import type { WorkerMessage } from "./messages.ts"
import { Rollup } from "./rollup.ts"
import { scanAll } from "./scan.ts"

const rescanMs = 30_000
const progressEveryMs = 250
const ignoreProgress = () => {}

const env = workerData as Env
const dir = cacheDir(env)
const cache = loadCache(dir)
const rollup = Rollup.from(cache)

function post(message: WorkerMessage) {
  parentPort?.postMessage(message)
}

function postUsage() {
  post({ type: "usage", entries: rollup.entries(), lastActivity: rollup.lastActivity(), codexLimits: cache.codexLimits })
}

function progressReporter(): (done: number, total: number) => void {
  let lastPost = 0
  return (done, total) => {
    const now = Date.now()
    if (now - lastPost < progressEveryMs && done < total) return
    lastPost = now
    post({ type: "progress", done, total })
  }
}

const errorText = (error: unknown) => (error instanceof Error ? error.message : String(error))

function saveCacheOrReport() {
  try {
    saveCache(dir, cache)
  } catch (error) {
    post({ type: "error", message: `cache not saved: ${errorText(error)}` })
  }
}

async function scanOnce(firstScan: boolean) {
  try {
    const { changed } = await scanAll(env, cache, rollup, firstScan ? progressReporter() : ignoreProgress)
    if (!changed && !firstScan) return
    saveCacheOrReport()
    postUsage()
  } catch (error) {
    post({ type: "error", message: `scan failed: ${errorText(error)}` })
  }
}

async function scanForever() {
  for (let firstScan = true; ; firstScan = false) {
    await scanOnce(firstScan)
    await new Promise((resolve) => setTimeout(resolve, rescanMs))
  }
}

postUsage()
void scanForever()
