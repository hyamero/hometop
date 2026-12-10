# hometop

A btop-style home dashboard for your terminal. One glance shows how your Mac is
doing, how close you are to the plan limits of the AI coding tools you use, how
many tokens you spent (with the API-equivalent cost), and your GitHub
contribution grid.

```sh
npx hometop
```

## What it shows

Each tab is a set of boxes. Every box has a number in its title; press that
number to hide the box, and its neighbours grow into the space. The bar at the
bottom lists every box on the tab, so you can see what you hid (struck through)
and which key brings it back. A box marked `⋯` has no room at this terminal
size.

- **Overview**: `¹mac` (CPU, GPU, memory, network and disk, with temperatures),
  `²ai` (each tool's limit meters and resets), `³tokens` (tokens per day), and
  `⁴github` (the contribution grid and streak).
- **System**: `¹cpu` (history and every core), `²mem`, `³net`, `⁴disks`, and
  `⁵proc` (the process list).
- **AI**: `¹limits` (every window each tool reports), `²chart` (30 days of
  tokens by tool), and `³models` (tokens and cost per model).

AI tools appear when hometop finds them:

| Tool | Plan limits | Token usage |
| --- | --- | --- |
| Claude Code | yes | `~/.claude/projects` |
| Codex | yes | `~/.codex/sessions` |
| OpenCode | — | its local database |
| Gemini CLI | — | `~/.gemini/tmp` |
| GitHub Copilot | yes, via `gh` | — |

Cost is always API-equivalent, computed from LiteLLM's public price table. It
is what the tokens would cost on the API, not what your subscription costs.

## Requirements

- macOS
- Node.js 24 or newer
- Optional: `claude`, `codex`, `opencode`, `gemini`, and `gh` (signed in) for
  the panels that use them. Each panel works on its own; a missing tool only
  hides or quiets its own panel.

## Make it yours

hometop greets you in the header and, when the terminal is wide enough, writes
your name in big pixel letters in the Overview's `mac` box. The name is your
GitHub login (from `gh`), or your macOS username when `gh` isn't signed in. To
use another name:

```sh
HOMETOP_NAME=dale npx hometop
```

## Keys

| Key | Action |
| --- | --- |
| `Tab`, `Shift-Tab`, click | Switch tabs |
| `o` / `s` / `a` | Open Overview, System or AI |
| `1`–`6` | Hide or show a box, the wallpaper included |
| `m`, `Esc` | Open the menu |
| `?`, `h` | Help |
| `c` / `f` / `d` | Next wallpaper scene / fish / mood |
| click | Play with the wallpaper: ripple a pond, flare a star, put up birds, scatter butterflies, send glints along the planet's edge |
| move the mouse | Ripple a pond |
| `←` / `→` | Change the process sort (System tab) |
| `↑` / `↓` | Select a process (System tab) |
| `r` | Reverse the process order (System tab) |
| `q`, `Ctrl-C` | Quit |

Charts and contribution days show details when you hover them.

## Menu and settings

The menu (`m`) has Options, Help and Quit. Options lets you untick AI tools you
don't want to see: an unticked tool disappears from every tab and hometop stops
checking its limits. You can also turn temperatures on or off, set how often
system stats refresh (1, 2 or 5 seconds), and pick the wallpaper, its fish and
its mood.

Settings and hidden boxes are saved to `~/.config/hometop/config.json` (or
`$XDG_CONFIG_HOME/hometop/config.json`).

## Wallpaper

When a tab has rows no box needs, an animated pixel wallpaper fills them: above
github on the Overview, below the boxes elsewhere. Pick it under
Options → Wallpaper:

- **Scene:** Nebula, Ridgeline, Meadow, Orbit, three ponds (Lily cover, Clear
  shallows, Maple bridge), None, or one of your own.
- **Fish:** what swims in a pond. Koi, goldfish, medaka, turtles, frogs and
  tadpoles, catfish, ducks, axolotls, or a mix. Auto gives each pond its own:
  koi under the lilies, a mix in the shallows, ducks by the maple bridge.
- **Mood:** Auto follows your clock and fades through dawn and dusk. Day and
  Night hold the light. Rain keeps the clock's light and adds rain, or snow on
  the ridgeline.

The wallpaper pauses while the menu is open, slows to one frame a second after
five minutes without input, and costs nothing when there is no room for it.

### Make your own

A wallpaper is a JavaScript module in `~/.config/hometop/wallpapers/` (or
`$XDG_CONFIG_HOME/hometop/wallpapers/`). It shows up under Scene the next time
you open Options. It runs inside hometop with your permissions, like any
script you run, so only add scripts you trust.

```js
export const name = "Lava lamp"          // optional: the name in Options
export const surface = "water"           // optional: rain makes ripples on it

// Called about eight times a second. Paint every pixel, in daylight colours:
// hometop darkens them for night and adds rain afterwards.
export function draw(canvas, seconds, mood) {
  // canvas.width, canvas.height: pixels; each terminal cell is two pixels tall
  // canvas.set(x, y, 0xrrggbb), canvas.get(x, y), canvas.fill(0xrrggbb)
  // canvas.light(x, y, 0xrrggbb): a pixel that glows, so night leaves it bright
  // mood.daylight, mood.rain, mood.warmth: 0 to 1, for scenes that react to them
}
```

`draw` must be synchronous. A wallpaper that throws, returns a promise, takes
more than 25 ms a frame on average, or 250 ms in a single frame is turned off
until you edit the file, and its box says why. A script that hasn't finished
loading after 2 seconds is skipped.

To have an agent write one, give it this prompt:

> Write a hometop wallpaper: one ES module saved as
> `~/.config/hometop/wallpapers/<name>.js` that exports `draw(canvas, seconds, mood)`
> and optionally `name` and `surface = "water"`. `canvas` has `width`, `height`,
> `set(x, y, color)`, `get(x, y)`, `fill(color)` and `light(x, y, color)`;
> colours are `0xrrggbb` numbers and pixels are square (a terminal cell is two
> pixels tall). Paint every pixel each call, in daylight colours, and animate
> from `seconds`. Keep each call under 5 ms for a 200 × 60 canvas: no
> allocation in the pixel loops, no imports, no I/O. The scene is: <describe it>.

## Temperatures

hometop shows CPU, SSD and battery temperatures when the Xcode command-line
tools are installed (`xcode-select --install`). It reads them with a small
Swift helper (`helpers/temps.swift`) that asks macOS's sensor service, with no
`sudo`. Without the command-line tools the temperatures stay hidden, and
hometop never starts the helper.

## Privacy

hometop only asks the CLIs you are already signed in to (`claude`, `codex`,
`gh`) for your limits, and reads the usage logs those tools keep on your
machine. It never reads credentials or tokens, and it makes no model requests.
Its own cache lives in `~/.cache/hometop`.

## Development

```sh
npm install
npm run dev         # run from source
npm test            # tests and layout snapshots
npm run typecheck
npm run build:js    # compile to dist/ for npm
```

`npm run update-prices` regenerates `src/prices.ts` from LiteLLM.

## Credits

hometop's look takes its inspiration from [btop](https://github.com/aristocratos/btop)
by aristocratos (Apache-2.0): numbered boxes with hotkeys in their titles,
braille graphs, and a menu. hometop is a separate TypeScript program and
contains no btop code.

## License

Apache-2.0. Model price data from [LiteLLM](https://github.com/BerriAI/litellm)
(MIT); see `NOTICE`.
