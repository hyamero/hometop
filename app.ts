import {
  createTransition,
  type Frame,
  matchesShortcut,
  type Rect,
  runApp,
  setCell,
  split,
  text,
  type Transition,
  truncate,
} from "tui"

// A service's dashboard, on numbers it makes up. Everything but the text is drawn a pixel at a
// time, two to a cell, into one picture of the screen that's then written to the cells.
const TICK = 250
const HISTORY = 256
const UPPER = 0x2580
// A pixel with this bit is part of a gradient: it's dithered between the 32 levels a channel has.
const SMOOTH = 0x1000000
const BAYER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5]

// The flat colors are ones the cells show exactly, so text drawn over them has the same ground.
// Grays for the surfaces and the text, and five accents that each mean one thing: blue for
// traffic, teal for the cache, green for healthy, amber for slow or in progress, red for errors.
const PANEL = 0x0a0a0a
const RAISED = 0x1f1f1f
const GRID = 0x1a1a1a
const WHITE = 0xffffff
const TEXT = 0xededed
const MUTED = 0xa1a1a1
const FAINT = 0x6e6e6e
const BLUE = 0x52a8ff
const TEAL = 0x0ac7b4
const GREEN = 0x62c073
const AMBER = 0xffb224
const RED = 0xff6166

let seed = 11
function random() {
  seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0
  return seed / 4294967296
}

// The picture: a color for every pixel of the screen.
let pixels = new Uint32Array(0)
let across = 0
let down = 0
// A line's height at each pixel across, for the curve being drawn.
const heights = new Float32Array(1024)

function mix(from: number, to: number, share: number) {
  const s = share <= 0 ? 0 : share >= 1 ? 1 : share
  const red = (from >> 16) & 255
  const green = (from >> 8) & 255
  const blue = from & 255
  return (
    (Math.round(red + (((to >> 16) & 255) - red) * s) << 16) |
    (Math.round(green + (((to >> 8) & 255) - green) * s) << 8) |
    Math.round(blue + ((to & 255) - blue) * s)
  )
}

/** Blends a color over a pixel. */
function dot(x: number, y: number, color: number, alpha: number) {
  if (x < 0 || y < 0 || x >= across || y >= down || alpha <= 0) {
    return
  }
  const at = y * across + x
  pixels[at] = alpha >= 1 ? color : SMOOTH | mix((pixels[at] ?? 0) & WHITE, color, alpha)
}

function block(left: number, top: number, right: number, bottom: number, color: number) {
  for (let y = Math.max(0, top); y < Math.min(down, bottom); y++) {
    for (let x = Math.max(0, left); x < Math.min(across, right); x++) {
      pixels[y * across + x] = color
    }
  }
}

/** A panel's ground, with its corners cut. */
function panel(rect: Rect) {
  const right = rect.x + rect.columns
  const bottom = (rect.y + rect.rows) * 2
  block(rect.x, rect.y * 2, right, bottom, PANEL)
  block(rect.x, rect.y * 2, rect.x + 1, rect.y * 2 + 1, 0)
  block(right - 1, rect.y * 2, right, rect.y * 2 + 1, 0)
  block(rect.x, bottom - 1, rect.x + 1, bottom, 0)
  block(right - 1, bottom - 1, right, bottom, 0)
}

// Where each curve's edge falls, for the cells that draw it finer than a pixel: an eighth of a
// cell at a time.
const edgeX = new Int32Array(4096)
const edgeY = new Float32Array(4096)
const edgeColor = new Uint32Array(4096)
const edgeAbove = new Uint32Array(4096)
let edgeCount = 0

/**
 * The curve in `heights`: what's under it filled, brightest along its edge and fading down. Its
 * first `fade` pixels across come in from nothing.
 */
function curve(
  left: number,
  top: number,
  width: number,
  height: number,
  color: number,
  fill: number,
  fade = 0,
) {
  const bottom = top + height
  const bright = mix(color, WHITE, 0.35)
  for (let x = 0; x < width; x++) {
    const line = Math.max(top, Math.min(bottom - 0.25, heights[x] ?? bottom))
    const share = x < fade ? x / fade : 1
    // What the edge's cell has above the line: the picture as it was before this curve.
    const above = (pixels[Math.floor(line) * across + left + x] ?? 0) & WHITE
    for (let y = Math.floor(line); y < bottom; y++) {
      const under = y + 0.5 - line
      if (under > 0) {
        const depth = under / Math.max(1, bottom - line)
        const alpha = fill * (1 - depth) ** 1.7 + 0.7 * Math.exp(-under / 1.3)
        dot(left + x, y, color, Math.min(0.96, alpha) * share)
      }
    }
    if (edgeCount < edgeX.length) {
      edgeX[edgeCount] = left + x
      edgeY[edgeCount] = line
      edgeColor[edgeCount] = mix(above, bright, share)
      edgeAbove[edgeCount] = above
      edgeCount++
    }
  }
}

/** Draws the curves' edges over the picture: a block an eighth of a cell fine, on what's above it. */
function edges(frame: Frame) {
  for (let index = 0; index < edgeCount; index++) {
    const x = edgeX[index] ?? 0
    const y = (edgeY[index] ?? 0) / 2
    const cell = Math.floor(y)
    const filled = Math.round((1 - (y - cell)) * 8)
    // A line at the very bottom of a cell fills the one below instead.
    const row = filled > 0 ? cell : cell + 1
    const style = frame.styles.rgb(edgeColor[index] ?? 0, edgeAbove[index] ?? 0)
    setCell(frame.cells, x, row, UPPER + (filled > 0 ? filled : 8), style)
  }
}

/** A glyph on the picture's own color at a cell: a marker, or a hairline. */
function mark(frame: Frame, x: number, row: number, glyph: number, color: number) {
  const under = (pixels[row * 2 * across + x] ?? 0) & WHITE
  setCell(frame.cells, x, row, glyph, frame.styles.rgb(color, under))
}

/** A soft round light at a point, kept inside `clip`'s pixels (left and top in, right and bottom out). */
function glow(
  x: number,
  y: number,
  radius: number,
  color: number,
  strength: number,
  clip: { left: number; top: number; right: number; bottom: number },
) {
  const top = Math.max(clip.top, Math.floor(y - radius))
  const bottom = Math.min(clip.bottom - 1, y + radius)
  const left = Math.max(clip.left, Math.floor(x - radius))
  const right = Math.min(clip.right - 1, x + radius)
  for (let py = top; py <= bottom; py++) {
    for (let px = left; px <= right; px++) {
      const share = 1 - Math.hypot(px - x, py + 0.5 - y) / radius
      if (share > 0) {
        dot(px, py, color, strength * share * share)
      }
    }
  }
}

/** A thin bar, a pixel tall: its track, and what's filled of it, brighter toward its end. */
function bar(left: number, y: number, width: number, share: number, color: number) {
  block(left, y, left + width, y + 1, RAISED)
  const filled = Math.max(0, Math.min(1, share)) * width
  for (let x = 0; x < filled; x++) {
    const tone = mix(mix(color, PANEL, 0.6), color, (x + 1) / filled)
    dot(left + x, y, tone, Math.min(0.999, filled - x))
  }
}

// Digits three pixels across and five down, a row of each in three bits, then `,` `.` and `%`.
const GLYPHS = [
  [7, 5, 5, 5, 7],
  [2, 6, 2, 2, 7],
  [7, 1, 7, 4, 7],
  [7, 1, 7, 1, 7],
  [5, 5, 7, 1, 1],
  [7, 4, 7, 1, 7],
  [7, 4, 7, 5, 7],
  [7, 1, 1, 2, 2],
  [7, 5, 7, 5, 7],
  [7, 5, 7, 1, 7],
]

/** Writes a number in pixels and returns how many it took across. */
function digits(left: number, top: number, value: string, color: number) {
  let x = left
  for (let index = 0; index < value.length; index++) {
    const code = value.charCodeAt(index)
    if (code === 0x2c || code === 0x2e) {
      block(x, top + 4, x + 1, top + (code === 0x2c ? 6 : 5), color)
      x += 2
      continue
    }
    const glyph = GLYPHS[code - 0x30]
    if (glyph) {
      for (let row = 0; row < 5; row++) {
        const bits = glyph[row] ?? 0
        for (let column = 0; column < 3; column++) {
          if (bits & (4 >> column)) {
            block(x + column, top + row, x + column + 1, top + row + 1, color)
          }
        }
      }
    }
    x += 4
  }
  return x - left - 1
}

/** Writes the picture's pixels in a rect to its cells. */
function flush(frame: Frame, rect: Rect) {
  for (let row = rect.y; row < rect.y + rect.rows; row++) {
    for (let column = rect.x; column < rect.x + rect.columns; column++) {
      const at = row * 2 * across + column
      const upper = pixels[at] ?? 0
      const lower = pixels[at + across] ?? 0
      const cell = ((row & 1) << 3) | (column & 3)
      const style = frame.styles.rgb(
        upper & WHITE,
        lower & WHITE,
        upper & SMOOTH ? ((BAYER[cell] ?? 0) + 0.5) / 16 : 0.5,
        lower & SMOOTH ? ((BAYER[cell + 4] ?? 0) + 0.5) / 16 : 0.5,
      )
      setCell(frame.cells, column, row, UPPER, style)
    }
  }
}

function hex(color: number) {
  return `#${color.toString(16).padStart(6, "0")}` as `#${string}`
}

function ink(frame: Frame, fg: number, bg: number, bold = false) {
  return frame.styles.style({ fg: hex(fg), bg: hex(bg), bold })
}

function makeInks(frame: Frame) {
  return {
    plain: ink(frame, TEXT, PANEL),
    bold: ink(frame, WHITE, PANEL, true),
    muted: ink(frame, MUTED, PANEL),
    faint: ink(frame, FAINT, PANEL),
    blue: ink(frame, BLUE, PANEL),
    teal: ink(frame, TEAL, PANEL),
    amber: ink(frame, AMBER, PANEL),
    red: ink(frame, RED, PANEL),
    tip: ink(frame, WHITE, RAISED, true),
    tipMuted: ink(frame, MUTED, RAISED),
    tipBlue: ink(frame, BLUE, RAISED),
    tipTeal: ink(frame, TEAL, RAISED),
    bare: frame.styles.style({ fg: hex(MUTED) }),
    bareFaint: frame.styles.style({ fg: hex(FAINT) }),
    bareGreen: frame.styles.style({ fg: hex(GREEN) }),
    green: ink(frame, GREEN, PANEL),
  }
}
let inks: ReturnType<typeof makeInks> | null = null

function commas(value: number) {
  return Math.round(value).toLocaleString("en-US")
}

interface Metric {
  name: string
  unit: string
  color: number
  /** Whether a rise is good news. */
  up: boolean
  places: number
  history: Float32Array
  shown: Transition
  /** What it reads this frame. */
  value: string
}

function metric(name: string, unit: string, color: number, up: boolean, places: number): Metric {
  return {
    name,
    unit,
    color,
    up,
    places,
    history: new Float32Array(HISTORY),
    shown: createTransition(0, { duration: 500 }),
    value: "",
  }
}

const requests = metric("Requests", "req/s", BLUE, true, 0)
const cached = metric("Cache hit rate", "%", TEAL, true, 1)
const latency = metric("p99 latency", "ms", AMBER, false, 0)
const errors = metric("Error rate", "%", RED, false, 2)
const metrics = [requests, cached, latency, errors]
// The requests the cache answered, for the chart.
const hits = new Float32Array(HISTORY)

function region(name: string, base: number, period: number, ping: number) {
  return { name, base, period, ping, load: createTransition(base, { duration: 700 }) }
}
const regions = [
  region("iad1", 0.62, 17, 18),
  region("sfo1", 0.48, 24, 24),
  region("fra1", 0.71, 31, 31),
  region("hnd1", 0.38, 38, 42),
  region("gru1", 0.3, 45, 57),
  region("syd1", 0.24, 52, 63),
]

// A week of requests, in buckets of two hours: busy by day, quiet at the weekend.
const DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
const BUCKETS = 12
const NOW = 7
const heat = new Float32Array(DAYS.length * BUCKETS)
for (let day = 0; day < DAYS.length; day++) {
  for (let bucket = 0; bucket < BUCKETS; bucket++) {
    const daylight = Math.max(0, Math.sin(((bucket - 2.2) / 9.5) * Math.PI))
    const week = day === 5 ? 0.5 : day === 6 ? 0.42 : 0.82 + day * 0.035
    heat[day * BUCKETS + bucket] = Math.min(1, (0.1 + 0.9 * daylight) * week + random() * 0.14)
  }
}

interface Deployment {
  project: string
  branch: string
  commit: string
  message: string
  /** The tick it was queued at. */
  at: number
  /** How many ticks it builds for. */
  takes: number
  failed: boolean
}
const PROJECTS = ["storefront", "docs", "checkout", "dashboard", "auth", "search"]
const BRANCHES = ["main", "main", "fix-delivery-date", "main", "upgrade-parser", "cache-headers"]
const MESSAGES = [
  "Pass the date to formatDelivery",
  "Cache product pages for an hour",
  "Upgrade the date parser",
  "Fix the header's focus ring",
  "Add a health check for the queue",
  "Stream the search results",
  "Remove the old pricing page",
]
const deployments: Deployment[] = []
let ticks = 0
let clock = 0
// How far the frame is into its tick, 0 to 1: what the charts slide by.
let phase = 0
let wander = 0
let spike = 0

function deploy(at: number) {
  const pick = Math.floor(random() * PROJECTS.length)
  deployments.unshift({
    project: PROJECTS[pick] ?? "storefront",
    branch: BRANCHES[pick] ?? "main",
    commit: Math.floor(random() * 0xfffffff)
      .toString(16)
      .padStart(7, "0"),
    message: MESSAGES[Math.floor(random() * MESSAGES.length)] ?? "",
    at,
    takes: 16 + Math.floor(random() * 22),
    failed: random() < 0.12,
  })
  deployments.length = Math.min(deployments.length, 10)
}

function push(history: Float32Array, value: number) {
  for (let index = 1; index < HISTORY; index++) {
    history[index - 1] = history[index] ?? 0
  }
  history[HISTORY - 1] = value
}

function tick() {
  ticks++
  wander = wander * 0.93 + (random() - 0.5) * 70
  spike = spike * 0.82 + (random() < 0.025 ? 45 : 0)
  const rate =
    1480 + 220 * Math.sin(ticks / 43) + 110 * Math.sin(ticks / 13 + 1) + 60 * Math.sin(ticks / 5.3)
  const share = 0.72 + 0.09 * Math.sin(ticks / 29) + 0.03 * Math.sin(ticks / 7)
  push(requests.history, rate + wander)
  push(hits, (rate + wander) * share)
  push(cached.history, share * 100)
  push(latency.history, 112 + 26 * Math.sin(ticks / 23) + spike + random() * 5)
  push(errors.history, 0.21 + 0.09 * Math.sin(ticks / 31) + spike / 700 + random() * 0.02)
  if (ticks % 30 === 0) {
    deploy(ticks)
  }
}

// What the last minute looked like, before the first frame.
for (let index = 0; index < HISTORY + 40; index++) {
  tick()
}
deployments.length = 0
for (const before of [170, 120, 84, 52, 30, 8]) {
  deploy(ticks - before)
}

/** A history's value some samples back from the chart's right edge, between the two nearest. */
function sample(history: Float32Array, back: number) {
  const at = Math.max(0, HISTORY - 2 + phase - back)
  const index = Math.floor(at)
  const from = history[index] ?? 0
  return from + ((history[index + 1] ?? from) - from) * (at - index)
}

/** The mean of a history's samples around one, some samples back: steadier than one sample. */
function around(history: Float32Array, back: number) {
  let sum = 0
  for (let index = 0; index < 12; index++) {
    sum += history[HISTORY - 1 - back - index] ?? 0
  }
  return sum / 12
}

function cardPixels(frame: Frame, rect: Rect, item: Metric) {
  panel(rect)
  item.shown.to(around(item.history, 0))
  const shown = item.shown.update(frame)
  item.value = item.places ? shown.toFixed(item.places) : commas(shown)
  digits(rect.x + 2, (rect.y + 3) * 2, item.value, WHITE)
  const left = rect.x + 25
  // A column short of the card's edge, so the line stays inside its cut corners.
  const width = rect.x + rect.columns - 1 - left
  const top = (rect.y + 2) * 2
  const height = (rect.y + rect.rows) * 2 - top
  // Narrower than this, a sparkline is a few faint blocks rather than a line: leave it out.
  if (width < 8) {
    return
  }
  let low = Infinity
  let high = -Infinity
  for (let x = 0; x < width; x++) {
    const value = sample(item.history, width - 1 - x)
    low = Math.min(low, value)
    high = Math.max(high, value)
  }
  const range = Math.max(0.0001, high - low)
  for (let x = 0; x < width; x++) {
    const value = sample(item.history, width - 1 - x)
    heights[x] = top + height - 2 - ((value - low) / range) * (height - 4)
  }
  curve(left, top, width, height, item.color, 0.45, Math.min(10, width >> 2))
}

function cardText(frame: Frame, rect: Rect, item: Metric, look: ReturnType<typeof makeInks>) {
  text(frame, rect.x + 2, rect.y + 1, item.name, look.muted, rect)
  text(frame, rect.x + 3 + item.name.length, rect.y + 1, item.unit, look.faint, rect)
  const now = around(item.history, 0)
  const before = around(item.history, 48)
  const change = before ? ((now - before) / before) * 100 : 0
  const delta = `${change >= 0 ? "▲" : "▼"} ${Math.abs(change).toFixed(1)}%`
  const good = change >= 0 === item.up
  const x = rect.x + rect.columns - delta.length - 2
  text(frame, x, rect.y + 1, delta, good ? look.green : look.red, rect)
}

// Requests crossing the screen, one dot each: how far across it is, how fast it goes, the line
// it's on, and what became of it. As many cross as the request rate says.
const FLOW = 56
const SERVED = 0
const CACHED = 1
const SLOW = 2
const FAILED = 3
const flowAt = new Float32Array(FLOW)
const flowSpeed = new Float32Array(FLOW)
const flowLine = new Uint8Array(FLOW)
const flowKind = new Uint8Array(FLOW)
const FLOW_COLORS = [BLUE, TEAL, AMBER, RED]
// Every request since midnight: it counts up by the request rate on every frame.
let served = 48_201_337

function send(index: number, at: number) {
  flowAt[index] = at
  flowLine[index] = Math.floor(random() * 4)
  const chance = random()
  const failing = around(errors.history, 0) / 100
  const kind =
    chance < failing
      ? FAILED
      : chance < failing + 0.04
        ? SLOW
        : chance < 0.04 + around(cached.history, 0) / 100
          ? CACHED
          : SERVED
  flowKind[index] = kind
  // A slow one crawls, and one the cache answered is quickest.
  flowSpeed[index] =
    kind === SLOW
      ? 0.12 + random() * 0.08
      : kind === CACHED
        ? 0.55 + random() * 0.4
        : 0.3 + random() * 0.3
}

function flowPixels(frame: Frame, rect: Rect) {
  panel(rect)
  const rate = around(requests.history, 0)
  served += (rate * frame.delta) / 1000
  const left = rect.x + 1
  const width = rect.columns - 2
  const top = (rect.y + 1) * 2 + 1
  // The busier it is, the more of the dots are on their way.
  const busy = Math.min(FLOW, Math.round((rate / 2400) * FLOW))
  for (let index = 0; index < busy; index++) {
    let at = (flowAt[index] ?? 0) + ((flowSpeed[index] ?? 0) * frame.delta) / 1000
    if (at >= 1) {
      send(index, at - 1)
      at = flowAt[index] ?? 0
    } else {
      flowAt[index] = at
    }
    const color = FLOW_COLORS[flowKind[index] ?? 0] ?? BLUE
    const y = top + (flowLine[index] ?? 0)
    const head = left + Math.floor(at * width)
    const tail = 2 + Math.floor((flowSpeed[index] ?? 0) * 7)
    for (let back = 0; back <= tail; back++) {
      dot(head - back, y, color, back === 0 ? 1 : 0.5 * (1 - back / (tail + 1)) ** 2)
    }
  }
}

function flowText(frame: Frame, rect: Rect, look: ReturnType<typeof makeInks>) {
  text(frame, rect.x + 2, rect.y, "Live requests", look.bold, rect)
  if (rect.columns > 70) {
    text(frame, rect.x + 17, rect.y, "● served", look.blue, rect)
    text(frame, rect.x + 27, rect.y, "● cached", look.teal, rect)
    text(frame, rect.x + 37, rect.y, "● slow", look.amber, rect)
    text(frame, rect.x + 45, rect.y, "● failed", look.red, rect)
  }
  const total = commas(Math.floor(served))
  const today = " today"
  const right = rect.x + rect.columns - 2
  text(frame, right - today.length, rect.y, today, look.faint, rect)
  text(frame, right - today.length - total.length, rect.y, total, look.bold, rect)
}

for (let index = 0; index < FLOW; index++) {
  send(index, random())
}

// Where the chart's plot is this frame, in pixels, and what the pointer is over.
const plot = { left: 0, top: 0, width: 0, height: 0, peak: 1, at: -1, tipX: 0, tipY: 0 }
const marks = { upper: 0, lower: 0, edge: 0 }
const scale = createTransition(2000, { duration: 600 })

function level(value: number) {
  return plot.top + plot.height - (value / plot.peak) * (plot.height - 1)
}

function chartPixels(frame: Frame, rect: Rect) {
  panel(rect)
  plot.left = rect.x + 8
  plot.width = rect.columns - 10
  plot.top = (rect.y + 3) * 2
  plot.height = (rect.rows - 6) * 2
  plot.at = -1
  const { left, top, width, height } = plot
  if (width < 8 || height < 6) {
    plot.width = 0
    return
  }
  let most = 0
  for (let x = 0; x < width; x++) {
    most = Math.max(most, sample(requests.history, width - 1 - x))
  }
  scale.to(Math.ceil((most * 1.1) / 400) * 400)
  plot.peak = scale.update(frame)
  for (let x = 0; x < width; x++) {
    heights[x] = level(sample(requests.history, width - 1 - x))
  }
  curve(left, top, width, height, BLUE, 0.38)
  for (let x = 0; x < width; x++) {
    heights[x] = level(sample(hits, width - 1 - x))
  }
  curve(left, top, width, height, TEAL, 0.34)
  const inside = { left, top, right: left + width, bottom: top + height }

  // The pointer's column, or one that drifts until the pointer has moved.
  const pointer = frame.pointer
  let at = pointer.x - left
  if (pointer.x < 0) {
    at = Math.round(width * (0.5 + 0.32 * Math.sin(frame.time / 2600)))
  } else if (at < 0 || at >= width || pointer.y * 2 < top || pointer.y * 2 >= top + height) {
    at = -1
  }
  marks.edge = level(sample(requests.history, 0))
  glow(left + width - 1, marks.edge, 4 + 2 * Math.sin(frame.time / 300), BLUE, 0.8, inside)
  if (at < 0) {
    return
  }
  plot.at = at
  marks.upper = level(sample(requests.history, width - 1 - at))
  marks.lower = level(sample(hits, width - 1 - at))
  glow(left + at, marks.upper, 4, WHITE, 0.45, inside)
  glow(left + at, marks.lower, 4, WHITE, 0.45, inside)
  plot.tipX = at + 28 < width ? left + at + 3 : left + at - 26
  plot.tipY = Math.max(rect.y + 3, Math.min(rect.y + rect.rows - 8, (marks.upper >> 1) - 5))
  block(plot.tipX, plot.tipY * 2, plot.tipX + 24, (plot.tipY + 4) * 2, RAISED)
}

function two(value: number) {
  return String(value).padStart(2, "0")
}

function stamp(tickAt: number) {
  const seconds = 52320 + Math.floor((tickAt * TICK) / 1000)
  return `${two(Math.floor(seconds / 3600) % 24)}:${two(Math.floor(seconds / 60) % 60)}:${two(seconds % 60)}`
}

function chartText(frame: Frame, rect: Rect, look: ReturnType<typeof makeInks>) {
  text(frame, rect.x + 2, rect.y + 1, "Edge requests", look.bold, rect)
  text(frame, rect.x + 17, rect.y + 1, "per second", look.faint, rect)
  const legend = rect.x + rect.columns - 27
  if (legend > rect.x + 30) {
    text(frame, legend, rect.y + 1, "●", look.blue)
    text(frame, legend + 2, rect.y + 1, "Requests", look.muted)
    text(frame, legend + 13, rect.y + 1, "●", look.teal)
    text(frame, legend + 15, rect.y + 1, "Cache hits", look.muted)
  }
  const { left, top, width, height } = plot
  if (width === 0) {
    return
  }
  for (let line = 0; line < 4; line++) {
    const y = (top + Math.round(((height * line) / 4) * 0.5) * 2) / 2
    const label = `${((plot.peak * (4 - line)) / 4000).toFixed(1)}k`
    text(frame, left - label.length - 1, y, label, look.faint)
  }
  // A time under every tenth second, sliding with the chart.
  const axis = { x: left, y: rect.y + rect.rows - 2, columns: width, rows: 1 }
  for (let back = 0; back < width; back++) {
    const tickAt = ticks - 1 - back
    if (tickAt % 40 === 0 && back >= 3 && width - 1 - back >= 4) {
      text(frame, left + width - 5 - back, axis.y, stamp(tickAt), look.faint, axis)
    }
  }
  mark(frame, left + width - 1, marks.edge >> 1, 0x25cf, WHITE)
  if (plot.at < 0) {
    return
  }
  // The pointer's hairline, a dot on each curve, and what they read.
  for (let row = top / 2; row < (top + height) / 2; row++) {
    mark(frame, left + plot.at, row, 0x2502, 0x6f6f8c)
  }
  mark(frame, left + plot.at, marks.upper >> 1, 0x25cf, WHITE)
  mark(frame, left + plot.at, marks.lower >> 1, 0x25cf, WHITE)
  const back = width - 1 - plot.at
  const total = sample(requests.history, back)
  const answered = sample(hits, back)
  const x = plot.tipX
  const y = plot.tipY
  for (let row = y; row < y + 4; row++) {
    for (let column = x; column < x + 24; column++) {
      setCell(frame.cells, column, row, 0x20, look.tip)
    }
  }
  text(frame, x + 2, y, stamp(ticks - 1 - back), look.tipMuted)
  text(frame, x + 2, y + 1, "●", look.tipBlue)
  text(frame, x + 4, y + 1, "Requests", look.tipMuted)
  text(frame, x + 16, y + 1, commas(total).padStart(6), look.tip)
  text(frame, x + 2, y + 2, "●", look.tipTeal)
  text(frame, x + 4, y + 2, "Cache hits", look.tipMuted)
  text(frame, x + 16, y + 2, commas(answered).padStart(6), look.tip)
  text(frame, x + 4, y + 3, "Hit rate", look.tipMuted)
  text(frame, x + 16, y + 3, `${((answered / total) * 100).toFixed(1)}%`.padStart(6), look.tip)
}

// The week's grid this frame: how many days and buckets fit, and the cell under the pointer.
const grid = { left: 0, top: 0, days: 0, buckets: 0, day: -1, bucket: -1 }

function warmth(value: number) {
  return value < 0.7
    ? mix(0x10202e, BLUE, value / 0.7)
    : mix(BLUE, 0xe6f2ff, ((value - 0.7) / 0.3) * 0.7)
}

function heatPixels(frame: Frame, rect: Rect) {
  panel(rect)
  grid.days = Math.max(0, Math.min(DAYS.length, Math.floor((rect.rows - 5) / 2)))
  grid.buckets = Math.max(0, Math.min(BUCKETS, Math.floor((rect.columns - 8) / 4)))
  grid.left = rect.x + 7
  grid.top = (rect.y + 3) * 2
  grid.day = -1
  grid.bucket = -1
  const pointer = frame.pointer
  const first = DAYS.length - grid.days
  for (let row = 0; row < grid.days; row++) {
    for (let bucket = 0; bucket < grid.buckets; bucket++) {
      const x = grid.left + bucket * 4
      const y = grid.top + row * 4
      const day = first + row
      const today = day === DAYS.length - 1
      if (today && bucket > NOW) {
        block(x, y, x + 3, y + 3, GRID)
        continue
      }
      let color = warmth(heat[day * BUCKETS + bucket] ?? 0)
      if (today && bucket === NOW) {
        color = mix(color, WHITE, 0.3 + 0.3 * Math.sin(frame.time / 300))
      }
      if (pointer.x >= x && pointer.x < x + 3 && pointer.y * 2 >= y - 1 && pointer.y * 2 < y + 3) {
        grid.day = day
        grid.bucket = bucket
        color = mix(color, WHITE, 0.45)
      }
      block(x, y, x + 3, y + 3, color)
    }
  }
  // Less to more, in the title's row, unless the pointer's cell reads there.
  if (grid.day < 0 && rect.columns >= 50) {
    const left = rect.x + rect.columns - 22
    for (let step = 0; step < 5; step++) {
      block(
        left + step * 3,
        (rect.y + 1) * 2,
        left + step * 3 + 2,
        (rect.y + 2) * 2,
        warmth(step / 4),
      )
    }
  }
}

function heatText(frame: Frame, rect: Rect, look: ReturnType<typeof makeInks>) {
  text(frame, rect.x + 2, rect.y + 1, "Requests by hour", look.bold, rect)
  const first = DAYS.length - grid.days
  const right = rect.x + rect.columns
  if (grid.day >= 0) {
    const value = heat[grid.day * BUCKETS + grid.bucket] ?? 0
    const note = `${DAYS[grid.day] ?? ""} ${two(grid.bucket * 2)}:00 · ${(value * 9.6).toFixed(1)}M`
    text(frame, right - note.length - 2, rect.y + 1, note, look.muted, rect)
  } else if (rect.columns >= 50) {
    text(frame, right - 27, rect.y + 1, "less", look.faint, rect)
    text(frame, right - 6, rect.y + 1, "more", look.faint, rect)
  }
  for (let row = 0; row < grid.days; row++) {
    text(frame, rect.x + 2, rect.y + 3 + row * 2, DAYS[first + row] ?? "", look.faint, rect)
  }
  const below = rect.y + 3 + grid.days * 2
  for (let bucket = 0; bucket < grid.buckets; bucket += 3) {
    text(frame, grid.left + bucket * 4, below, two(bucket * 2), look.faint, rect)
  }
}

function regionPixels(frame: Frame, rect: Rect) {
  panel(rect)
  regions.forEach((place, index) => {
    const row = rect.y + 2 + index
    if (row >= rect.y + rect.rows - 1) {
      return
    }
    place.load.to(
      Math.max(0.05, Math.min(0.97, place.base + 0.2 * Math.sin(ticks / place.period + index))),
    )
    const value = place.load.update(frame)
    const color = value > 0.8 ? RED : value > 0.66 ? AMBER : BLUE
    bar(rect.x + 8, row * 2 + 1, rect.columns - 24, value, color)
  })
}

function regionText(frame: Frame, rect: Rect, look: ReturnType<typeof makeInks>) {
  text(frame, rect.x + 2, rect.y + 1, "Regions", look.bold, rect)
  const note = "load · latency"
  text(frame, rect.x + rect.columns - note.length - 2, rect.y + 1, note, look.faint, rect)
  regions.forEach((place, index) => {
    const row = rect.y + 2 + index
    if (row >= rect.y + rect.rows - 1) {
      return
    }
    const value = place.load.update(frame)
    const right = rect.x + rect.columns
    text(frame, rect.x + 2, row, place.name, look.plain, rect)
    text(frame, right - 14, row, `${Math.round(value * 100)}%`.padStart(4), look.muted, rect)
    const ping = `${Math.round(place.ping + value * 14)} ms`
    text(frame, right - ping.length - 2, row, ping, look.faint, rect)
  })
}

/** How much of a deployment's build is done, or -1 once it's over. */
function progress(item: Deployment) {
  const since = ticks - item.at
  return since < item.takes ? Math.max(0, (since - 3 + phase) / (item.takes - 3)) : -1
}

function deployPixels(rect: Rect) {
  panel(rect)
  deployments.slice(0, rect.rows - 3).forEach((item, index) => {
    const done = progress(item)
    if (done >= 0 && rect.columns > 100) {
      bar(rect.x + rect.columns - 28, (rect.y + 2 + index) * 2 + 1, 16, done, AMBER)
    }
  })
}

function age(since: number) {
  const seconds = Math.floor((since * TICK) / 1000)
  return seconds < 60 ? `${seconds}s ago` : `${Math.floor(seconds / 60)}m ago`
}

function deployText(frame: Frame, rect: Rect, look: ReturnType<typeof makeInks>) {
  text(frame, rect.x + 2, rect.y + 1, "Deployments", look.bold, rect)
  const wide = rect.columns > 100
  const right = rect.x + rect.columns
  deployments.slice(0, rect.rows - 3).forEach((item, index) => {
    const y = rect.y + 2 + index
    const since = ticks - item.at
    const done = progress(item)
    if (done >= 0) {
      // A build's dot breathes between amber and the panel.
      const breath = Math.round((0.35 + 0.65 * (0.5 - 0.5 * Math.cos(frame.time / 220))) * 8) / 8
      text(frame, rect.x + 2, y, "●", ink(frame, mix(PANEL, AMBER, breath), PANEL), rect)
      text(frame, rect.x + 4, y, since < 3 ? "Queued" : "Building", look.amber, rect)
    } else if (item.failed) {
      text(frame, rect.x + 2, y, "✕ Error", look.red, rect)
    } else {
      text(frame, rect.x + 2, y, "● Ready", look.green, rect)
    }
    text(frame, rect.x + 14, y, item.project, look.plain, rect)
    const told = age(since)
    text(frame, right - told.length - 2, y, told, look.faint, rect)
    if (wide) {
      text(frame, rect.x + 27, y, item.branch, look.blue, rect)
      text(frame, rect.x + 47, y, item.commit, look.faint, rect)
      // Up to a gap before the build's bar, cut with an ellipsis rather than mid-word.
      const room = rect.columns - 90
      text(frame, rect.x + 57, y, truncate(item.message, room), look.muted, rect)
    }
  })
}

function view(frame: Frame) {
  clock += frame.delta
  while (clock >= TICK) {
    clock -= TICK
    tick()
  }
  phase = clock / TICK
  inks ??= makeInks(frame)
  const look = inks
  const { columns, rows } = frame.rect
  if (across !== columns || down !== rows * 2) {
    across = columns
    down = rows * 2
    pixels = new Uint32Array(across * down)
  }
  pixels.fill(0)
  edgeCount = 0

  const side = columns >= 150 ? 58 : 0
  const list = rows >= 36 ? 9 : rows >= 30 ? 7 : 0
  // The requests in flight get three rows when the chart can spare them.
  const stream = rows >= 34 ? 3 : 0
  const [header, top, , flow, , middle, , bottom, footer] = split(frame.rect, "rows", [
    2,
    7,
    1,
    stream,
    stream ? 1 : 0,
    -1,
    list ? 1 : 0,
    list,
    1,
  ])
  if (!header || !top || !flow || !middle || !bottom || !footer) {
    return
  }
  const band = { ...flow, x: 1, columns: columns - 2 }
  const body = { x: 1, y: top.y, columns: columns - 2, rows: footer.y - top.y }
  const shown = columns >= 110 ? 4 : columns >= 60 ? 2 : 1
  const cards = split({ ...top, x: 1, columns: columns - 2 }, "columns", Array(shown).fill(-1), 1)
  const beside = side ? [-1, side] : [-1]
  const [chart, right] = split({ ...middle, x: 1, columns: columns - 2 }, "columns", beside, 1)
  const [deploys, lower] = split({ ...bottom, x: 1, columns: columns - 2 }, "columns", beside, 1)
  // Beside the chart, the week when the regions have room below, and the regions when they don't.
  const week = right && lower && list && right.rows >= 11 ? right : null
  const places = week ? lower : right

  cards.forEach((rect, index) => {
    const item = metrics[index]
    if (item) {
      cardPixels(frame, rect, item)
    }
  })
  if (stream) {
    flowPixels(frame, band)
  }
  if (chart) {
    chartPixels(frame, chart)
  }
  if (week) {
    heatPixels(frame, week)
  }
  if (places && places.rows > 4) {
    regionPixels(frame, places)
  }
  if (list && deploys) {
    deployPixels(deploys)
  }
  flush(frame, body)
  edges(frame)

  text(frame, 2, header.y, "tui-web", { bold: true })
  text(frame, 10, header.y, "/ production", look.bare)
  if (columns >= 100) {
    text(frame, 26, header.y, " Overview ", look.tip)
    text(frame, 38, header.y, "Logs", look.bare)
    text(frame, 45, header.y, "Deployments", look.bare)
    text(frame, 59, header.y, "Firewall", look.bare)
  }
  // The rate counts the frames of the last second: until a second has passed, it would read low.
  const rate = frame.time > 1000 ? `${Math.min(60, frame.fps)} fps` : ""
  const status = "All systems normal"
  text(frame, columns - rate.length - 2, header.y, rate, look.bareFaint)
  const live = columns - "60 fps".length - status.length - 5
  text(frame, live - 2, header.y, Math.floor(frame.time / 600) % 2 ? "●" : "○", look.bareGreen)
  text(frame, live, header.y, status, look.bare)

  cards.forEach((rect, index) => {
    const item = metrics[index]
    if (item) {
      cardText(frame, rect, item, look)
    }
  })
  if (stream) {
    flowText(frame, band, look)
  }
  if (chart) {
    chartText(frame, chart, look)
  }
  if (week) {
    heatText(frame, week, look)
  }
  if (places && places.rows > 4) {
    regionText(frame, places, look)
  }
  if (list && deploys) {
    deployText(frame, deploys, look)
  }
  text(frame, 2, footer.y, "Move the pointer over a chart · q quits", look.bareFaint)
}

runApp({
  fps: 60,
  mouse: true,
  view,
  keys: (key) => {
    if (matchesShortcut(key, "q") || matchesShortcut(key, "ctrl+c")) {
      process.exit(0)
    }
    return false
  },
})
