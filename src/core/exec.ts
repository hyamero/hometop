import { execFile } from "node:child_process"

export class CommandError extends Error {
  readonly code: string | number | null
  readonly stderr: string

  constructor(message: string, code: string | number | null, stderr: string) {
    super(message)
    this.code = code
    this.stderr = stderr
  }
}

export function runCommand(command: string, args: string[], timeoutMs = 15_000): Promise<string> {
  return new Promise((resolve, reject) => {
    execFile(command, args, { timeout: timeoutMs, killSignal: "SIGKILL", maxBuffer: 16 * 1024 * 1024 }, (error, stdout, stderr) => {
      if (error) reject(new CommandError(error.message, error.code ?? null, stderr))
      else resolve(stdout)
    })
  })
}
