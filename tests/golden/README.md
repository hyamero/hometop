# Golden fixtures from hometop 0.1.0

These files record what the TypeScript app (hometop 0.1.0) draws, so the Rust port can prove it draws the same thing.
`scenarios.json` is written by hand. Everything else is generated, and the app that generated it is gone from this tree.

## Regenerating

The TypeScript app and its generator scripts (`scripts/golden.ts`, `widget-goldens.ts`, `js-sort.ts` and `logs-golden.ts`, with the test that checks `golden.ts` is deterministic) were written during the port, so they exist only in the history of the Rust port, under `legacy/`. Check out `332b1bb4d4593be985b2a955776c0ba314bb2a2a` (`docs: list third-party licences for the binary`, the last commit with `legacy/`), then:

```sh
git checkout 332b1bb4d4593be985b2a955776c0ba314bb2a2a
cd legacy && npm install && TZ=UTC node scripts/golden.ts ../tests/golden
```

`legacy/` there holds the `v0.1.0` tag's `src`, `test` and `helpers` unchanged, plus those scripts and `test/golden.test.ts`; the tag itself (`git checkout v0.1.0`) has the app at the repository root and none of the generators.
The generator refuses to run without `TZ=UTC`, and `legacy/test/golden.test.ts` runs it twice and checks that both runs are byte-identical.
To compare, the Rust harness must follow the conventions below.

## Screens: `screens/<name>.txt`

Each file starts with a line `columns rows`. Then come four blocks of `rows` lines each:

1. **Text**, as `app.screen()` gives it, with trailing spaces trimmed. The right half of a wide character adds no text.
2. **Foreground** colours, run-length encoded as `rrggbb*count` separated by spaces. `------` is the terminal's default colour.
3. **Background** colours, in the same encoding.
4. **Attributes**, run-length encoded as `flags*count`. Flags are any of `b` (bold), `d` (dim), `i` (italic), `u` (underline), `s` (strikethrough) and `r` (inverse), in that order. A cell with none of them is `-`.

Every block covers every cell of the row, so each line's counts add up to `columns`. The right half of a wide character is a cell of its own, with its own style.
Colours and attributes are read through tui's cell API (`app.cell(x, y)`). Packed colours are therefore the quantised values tui stores (hazard 1), not the colours that were requested.

### Running a scenario

Each scenario starts from a fresh app. 0.1.0 keeps module-level state, such as the wallpaper's canvas, start time, ripples and still cache, and the pond singletons. The generator gives each scenario its own process. The steps, in order:

1. `fixtureState()` (see `fixture-state.json`), then the scenario's `patch`:
   - `tab`, `scene`, `fish` and `mood` are set as given.
   - Each tab named in `hidden` gets its list replaced.
   - `menu` is set.
   - `nowOffsetMs` is added to `state.now`.
   - `tweak` names a fixed change. `limit-red-95` sets the first of `visibleTools` to have its `windows[0].usedPercent` at 95.
2. Open the app at `columns × rows` and draw the first frame.
3. Press each entry of `keys` in turn.
4. If `hover` is given, send a pointer move to it (`\x1b[<35;x+1;y+1M`).
5. If `click` is given, send a left press and then a release at it.
6. Run each of the `frames`.

`hover` and `click` coordinates are 0-based cells.

The keys handler copies 0.1.0's `onKey`. Every key and mouse report drops the still cache (`invalidateStill`) before `handleKey`, and that includes a click's release, which `handleKey` ignores.

Each frame copies the wallpaper timer's tick:

1. `state.now += 125`.
2. `requestWallpaperFrame()`.
3. Redraw.

That redraw is a still pass (hazard 20). If the still cache is valid, the boxes come back from the cache and only the wallpaper is drawn again. The first frame after input therefore draws in full, because input dropped the cache.

## Pixels: `pixels/*.txt`

There are two kinds of name:

- `<scene>-<mood>-<seconds>s-<w>x<h>.txt` for every built-in scene, with moods `day`, `night` and `rain` at 0 s and 7.5 s, at 160×80.
- `<scene>-<fish>-<mood>-<seconds>s-<w>x<h>.txt` for each pond stocked with each fish kind, with mood `day` at 3 s, at 120×60.

Parse names from the right: scene ids contain no `-`.

Each file comes from a fresh scene instance (`createScenes()`) and one canvas. The scene is drawn every 0.125 s from 0 s up to and including the target seconds, so a pond's stepper, its phase and its swimmers' travel build up. Only the last draw is recorded.

Each draw runs `drawWallpaper`'s pass order:

1. `draw`
2. `grade`
3. `lights`
4. `snow` if the scene's weather is snow, otherwise `rain`. Rain gets `wet` on water scenes and `null` elsewhere.

The mood is `targetMood(mood, fixtureNow)` with no easing. Ripples never move, because nothing drops into them. The canvas is recorded before `steady`.

The file starts with a line `w h`, then has `h` lines of `rrggbb*count` runs. Pixel values are masked to `0xffffff`, so the `LIT` bit that `lights` sets is not written.

## `jsmath.json`

This file has 2000 rows for each of `sin cos tan exp log log10 sqrt atan2 pow hypot **`. A unary row is `[x, result]` and a binary row is `[a, b, result]`. Every value is the 16-hex-digit IEEE-754 bit pattern Node produced.

## `fixture-state.json`

This is `fixtureState()` passed through `JSON.stringify`, with each `Map` turned into an object keyed by the pid as a string. It holds fractional doubles, so parse it with serde_json's `float_roundtrip` feature.

## Charts and widgets: `charts.json`, `widgets.json`

Written by `scripts/widget-goldens.ts` (run like `golden.ts`, above). Each scene holds `text` (rows as `app.screen()` gives them) and `cells`, `[x, y, char, fg, bg, bold]` for every non-blank cell; `src/view/expected.rs` compares them.

## Log index: `logs-cache.json`

Written by `scripts/logs-golden.ts` (run like `golden.ts`, above). It is the `index-v1.json` 0.1.0 saves after one scan of the scan tests' fixture home plus `tests/fixtures/logs`: the `home` tree copied over it, a `z-link` symlink to `p1` in `.claude/projects`, and an OpenCode database built from `opencode.sql`. The generator pretty-prints it, writes paths under the home as `$HOME`, and zeroes `mtimeMs` and `ino`, which differ on every run. `src/logs/scan.rs` builds the same home and compares.

## Rust-owned records

Everything above is a 0.1.0 record except what the Rust app writes itself:

- `rust/scenarios.json`, the scenarios added after 0.1.0, which `support::scenarios()` appends to `scenarios.json`.
- `rust/charts.json` and `rust/widgets.json`, which hold only the scenes whose drawing changed. A scene test reads its scene from the `rust/` file when that has it, else from the 0.1.0 file.
- Any `screens/<name>.txt` and `snapshots/` file re-blessed later.
- `fine-scenes.json`, every wallpaper scene at 87 × 20, baked from the design boards' generator at the times it lists. It replaces 0.1.0's `scenes.json`, since every scene has been redrawn. The koi pond, orbit, ringed giant, robot works, launch pad, spore forest and storm giant frames come from the app instead, since they were polished after the boards. `src/wallpaper/set` checks that the fine canvas matches it; blessing does not rewrite it.

`HOMETOP_BLESS=1 TZ=UTC cargo test` writes these from what the app draws instead of comparing. Blessing unchanged code leaves `git status` clean. Review the diff before committing a blessed file.

`HOMETOP_SHOW=<screen name> cargo test --test golden show -- --nocapture` prints a recorded screen in true colour.
