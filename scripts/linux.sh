#!/bin/sh
# Usage: linux.sh [--arch aarch64|x86_64] [--tty] <command>...
# Runs <command> in rust:1.95-alpine with the repo at /src, so Linux builds are static musl
# binaries. Each arch keeps its own target dir (target/linux-<arch>) and cargo home volume;
# LINUX_CARGO_HOME names a host directory to use as the cargo home instead, so CI can cache it.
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

# The command runs as the caller's uid, not root: root ignores file permissions, and files it left in
# a CI checkout would be root's.
# su-exec sets HOME from the passwd entry, which the host uid lacks, so it is set again after.
exec docker run --rm $tty --platform "$platform" \
  -v "$root":/src -w /src \
  -v "${LINUX_CARGO_HOME:-hometop-cargo-home-$arch}":/cargo-home \
  -e CARGO_HOME=/cargo-home -e CARGO_TARGET_DIR="/src/target/linux-$arch" \
  -e HOME=/tmp -e TZ=UTC -e TERM="${TERM:-xterm-256color}" \
  -e HOST_USER="$(id -u):$(id -g)" \
  rust:1.95-alpine \
  sh -c 'apk add --no-cache build-base git nodejs npm file su-exec >/dev/null &&
    rustup component add rustfmt clippy >/dev/null 2>&1 &&
    chown "$HOST_USER" /cargo-home &&
    exec su-exec "$HOST_USER" env HOME=/tmp "$@"' sh "$@"
