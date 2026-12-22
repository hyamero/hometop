#!/usr/bin/env node
const { spawn } = require("node:child_process")
const { constants } = require("node:os")

const supported = ["darwin", "linux", "win32"]

function binaryPath() {
  const { platform, arch } = process
  if (!supported.includes(platform)) return undefined
  try {
    return require.resolve(`@hyamero/hometop-${platform}-${arch}/bin/hometop${platform === "win32" ? ".exe" : ""}`)
  } catch {
    return undefined
  }
}

const binary = binaryPath()
if (!binary) {
  console.error(`hometop runs on macOS, Linux and Windows (arm64 or x64); no binary is installed for ${process.platform}-${process.arch}.`)
  console.error("If this is one of those, reinstall without --omit=optional.")
  process.exit(1)
}

// Sent to the launcher's pid alone, these would leave hometop drawing over the shell. SIGTSTP keeps
// its default: ctrl+z in hometop stops the whole process group, the launcher included.
// Node can't listen for SIGTERM on Windows.
const forwarded = process.platform === "win32" ? ["SIGINT", "SIGHUP"] : ["SIGTERM", "SIGHUP", "SIGINT"]
// Listening before the spawn leaves no moment when hometop runs but a signal would end only the launcher.
let child
for (const signal of forwarded) process.on(signal, () => child.kill(signal))
child = spawn(binary, process.argv.slice(2), { stdio: "inherit" })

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
