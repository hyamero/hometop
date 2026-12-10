import type { Canvas } from "../canvas.ts"
import { band, fbm, smoothstep } from "../paint.ts"
import type { Scene } from "../scenes.ts"
import { createTouches, type Touch } from "../touches.ts"

const ink = [0x10142e, 0x1b2550, 0x2c3f78, 0x4a67a0, 0x8fa6c6, 0xe6e0cc, 0xf3eedf] as const
const vein = 0xc9a24a
const swirlSeconds = 3
const swirlTurn = 2.6

function swirl(x: number, y: number, touches: Touch[], scale: number): readonly [number, number] {
  let px = x
  let py = y
  for (const touch of touches) {
    const dx = px - touch.x
    const dy = (py - touch.y) * 2
    const reach = 18 * scale
    const near = Math.exp(-(dx * dx + dy * dy) / (reach * reach))
    if (near < 0.01) continue
    const turn = swirlTurn * near * smoothstep(touch.age / 0.6) * (1 - smoothstep((touch.age - 1) / (swirlSeconds - 1)))
    const cos = Math.cos(turn)
    const sin = Math.sin(turn)
    px = touch.x + dx * cos - dy * sin
    py = touch.y + (dx * sin + dy * cos) / 2
  }
  return [px, py]
}

function paint(canvas: Canvas, seconds: number, touches: Touch[]): void {
  const { width, height } = canvas
  const scale = Math.max(1, Math.min(width, height * 2.5) / 120)
  const drift = seconds * 0.02
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const [sx, sy] = touches.length > 0 ? swirl(x, y, touches, scale) : [x, y]
      const u = sx / (38 * scale)
      const v = (sy * 2) / (38 * scale)
      const warpX = fbm(u + drift, v - drift * 0.6, 81)
      const warpY = fbm(u - drift * 0.7 + 4.2, v + drift, 82)
      const flow = fbm(u + warpX * 2.2, v + warpY * 2.2, 83)
      const stripes = Math.sin((flow * 6 + u * 0.8) * Math.PI)
      const value = 0.5 + stripes * 0.5
      canvas.set(x, y, Math.abs(stripes) < 0.025 && flow > 0.52 ? vein : band(ink, value, x, y, 0.9))
    }
  }
}

/** Ink marbling that flows a little each frame. Every pixel moves, so it draws at a slower pace. A click swirls the ink. */
export function createMarble(): Scene {
  const touches = createTouches(swirlSeconds, 3)
  return {
    id: "marble",
    name: "Marble",
    fps: 3,
    touch: (x, y) => touches.add(x, y),
    busy: () => touches.busy,
    draw: (canvas, seconds) => paint(canvas, seconds, touches.at(seconds)),
  }
}
