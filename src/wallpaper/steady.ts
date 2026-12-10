const visibleStep = 4

export type Steady = { settle(pixels: Uint32Array): Uint32Array<ArrayBuffer> }

const channelsWithin = (a: number, b: number) =>
  Math.abs(((a >> 16) & 255) - ((b >> 16) & 255)) <= visibleStep &&
  Math.abs(((a >> 8) & 255) - ((b >> 8) & 255)) <= visibleStep &&
  Math.abs((a & 255) - (b & 255)) <= visibleStep

/** Holds each pixel's shown colour until the picture moves it visibly, so faint shimmer does not rewrite terminal cells. */
export function createSteady(): Steady {
  let shown = new Uint32Array(0)
  return {
    settle(pixels) {
      if (shown.length !== pixels.length) {
        shown = Uint32Array.from(pixels)
        return shown
      }
      for (let index = 0; index < pixels.length; index++) {
        const next = pixels[index] ?? 0
        if (!channelsWithin(next, shown[index] ?? 0)) shown[index] = next
      }
      return shown
    },
  }
}
