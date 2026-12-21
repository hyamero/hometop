#!/bin/sh
# Usage: windows.sh <command>...
# Runs <command> in rust:1.95 (Debian) with the repo at /src, cross-compiling for x86_64-pc-windows-gnu
# with mingw-w64. Its target dir is target/windows-gnu.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)

if [ $# -eq 0 ]; then
  echo "usage: windows.sh <command>..." >&2
  exit 2
fi

# The command runs as the caller's uid, not root: root ignores file permissions, and files it left in
# a CI checkout would be root's. setpriv does not set HOME, so it is set after.
exec docker run --rm --platform linux/amd64 \
  -v "$root":/src -w /src \
  -v hometop-cargo-home-windows:/cargo-home \
  -e CARGO_HOME=/cargo-home -e CARGO_TARGET_DIR=/src/target/windows-gnu \
  -e CARGO_BUILD_TARGET=x86_64-pc-windows-gnu \
  -e HOME=/tmp -e TZ=UTC \
  -e HOST_USER="$(id -u):$(id -g)" \
  rust:1.95 \
  sh -c 'apt-get update -qq >/dev/null &&
    apt-get install -y -qq gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64 >/dev/null &&
    rustup target add x86_64-pc-windows-gnu >/dev/null 2>&1 &&
    rustup component add rustfmt clippy >/dev/null 2>&1 &&
    chown "$HOST_USER" /cargo-home &&
    exec setpriv --reuid "${HOST_USER%:*}" --regid "${HOST_USER#*:}" --clear-groups env HOME=/tmp "$@"' sh "$@"
