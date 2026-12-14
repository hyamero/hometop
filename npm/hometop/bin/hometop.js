#!/usr/bin/env node
const { spawn } = require("node:child_process")
const { constants } = require("node:os")

function binaryPath() {
  if (process.platform !== "darwin" && process.platform !== "linux") return undefined
  try {
    return require.resolve(`@hyamero/hometop-${process.platform}-${process.arch}/bin/hometop`)
  } catch {
    return undefined
  }
}

const binary = binaryPath()
if (!binary) {
  console.error(`hometop runs on macOS and Linux (arm64 or x64); no binary is installed for ${process.platform}-${process.arch}.`)
  console.error("If this is one of those, reinstall without --omit=optional.")
  process.exit(1)
}

const child = spawn(binary, process.argv.slice(2), { stdio: "inherit" })

// Sent to the launcher's pid alone, these would leave hometop drawing over the shell. SIGTSTP keeps
// its default: ctrl+z in hometop stops the whole process group, the launcher included.
const forwarded = ["SIGTERM", "SIGHUP", "SIGINT"]
for (const signal of forwarded) process.on(signal, () => child.kill(signal))

child.on("error", (error) => {
  console.error(error.message)
  process.exit(1)
})

child.on("exit", (code, signal) => {
  if (!signal) process.exit(code ?? 1)
  // Dies of the same signal; a signal Node ignores, such as SIGPIPE, ends with the shell's status for it.
  process.exitCode = 128 + constants.signals[signal]
  for (const name of forwarded) process.removeAllListeners(name)
  process.kill(process.pid, signal)
})
