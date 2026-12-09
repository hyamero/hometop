import { Worker } from "node:worker_threads"
import type { Env } from "../core/paths.ts"
import type { WorkerMessage } from "./messages.ts"

export type { WorkerMessage } from "./messages.ts"

const workerFile = import.meta.url.endsWith(".ts") ? "./worker.ts" : "./worker.js"

export function startUsageWorker(env: Env, onMessage: (message: WorkerMessage) => void): { stop(): Promise<void> } {
  const worker = new Worker(new URL(workerFile, import.meta.url), { workerData: env })
  worker.on("message", onMessage)
  worker.on("error", (error) => onMessage({ type: "error", message: error.message }))
  return {
    async stop() {
      await worker.terminate()
    },
  }
}
