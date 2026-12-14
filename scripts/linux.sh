#!/bin/sh
# Usage: linux.sh [--arch aarch64|x86_64] [--tty] <command>...
# Runs <command> in rust:1.95-alpine with the repo at /src, so Linux builds are static musl
# binaries. Each arch keeps its own target dir (target/linux-<arch>) and cargo registry volume.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)

case $(uname -m) in
  arm64 | aarch64) arch=aarch64 ;;
  *) arch=x86_64 ;;
esac
tty=
while [ $# -gt 0 ]; do
  case $1 in
    --arch) arch=$2; shift 2 ;;
    --tty) tty=-it; shift ;;
    *) break ;;
  esac
done
case $arch in
  aarch64) platform=linux/arm64 ;;
  x86_64) platform=linux/amd64 ;;
  *) echo "unknown arch $arch" >&2; exit 2 ;;
esac
if [ $# -eq 0 ]; then
  echo "usage: linux.sh [--arch aarch64|x86_64] [--tty] <command>..." >&2
  exit 2
fi

exec docker run --rm $tty --platform "$platform" \
  -v "$root":/src -w /src \
  -v "hometop-cargo-registry-$arch":/usr/local/cargo/registry \
  -e CARGO_TARGET_DIR="/src/target/linux-$arch" -e TZ=UTC -e TERM="${TERM:-xterm-256color}" \
  rust:1.95-alpine \
  sh -c 'apk add --no-cache build-base nodejs npm file >/dev/null &&
    rustup component add rustfmt clippy >/dev/null 2>&1 &&
    exec "$@"' sh "$@"
