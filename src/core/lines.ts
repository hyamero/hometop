import { spawn } from "node:child_process"
import { createInterface } from "node:readline"

export type RunLinesOptions<T> = {
  command: string
  args: string[]
  env?: NodeJS.ProcessEnv
  send: string[]
  pick: (message: unknown) => T | undefined
  timeoutMs?: number
}

function parseJson(line: string): unknown {
  try {
    return JSON.parse(line)
  } catch {
    return undefined
  }
}

/** Spawns a JSON-lines child, writes `send` to its stdin (left open), and resolves with the first message `pick` accepts. The child is always killed. */
export function runLines<T>(options: RunLinesOptions<T>): Promise<T> {
  const { command, args, env, send, pick, timeoutMs = 15_000 } = options
  return new Promise<T>((resolve, reject) => {
    const child = spawn(command, args, { env, stdio: ["pipe", "pipe", "ignore"] })
    let settled = false
    const finish = (settle: () => void) => {
      if (settled) return
      settled = true
      clearTimeout(timer)
      lines.close()
      child.kill("SIGKILL")
      settle()
    }
    const timer = setTimeout(
      () => finish(() => reject(new Error(`${command} timed out after ${timeoutMs} ms`))),
      timeoutMs,
    )
    const lines = createInterface({ input: child.stdout })
    lines.on("line", (line) => {
      const message = parseJson(line)
      if (message === undefined) return
      let picked: T | undefined
      try {
        picked = pick(message)
      } catch (error) {
        finish(() => reject(error))
        return
      }
      if (picked !== undefined) finish(() => resolve(picked))
    })
    child.on("error", (error) => finish(() => reject(error)))
    child.on("exit", (code, signal) =>
      finish(() => reject(new Error(`${command} exited (${signal ?? code}) before answering`))),
    )
    child.stdin.on("error", () => {})
    for (const line of send) child.stdin.write(`${line}\n`)
  })
}
