# hometop

A terminal dashboard (system stats, coding agents, AI plan limits, token cost,
GitHub grid) in Rust on ratatui, shipped as one native binary through npm
(`npm/`). Its behaviour started as a port of a 0.1.0 TypeScript version; the
golden fixtures still pin that output.

## Layout

- `src/main.rs` parses the command line (`src/cli/`) and opens the dashboard (`src/app.rs`).
- `src/cli/` holds the commands that print and exit: `hometop --help` lists them. `guide.md` (printed by `hometop wallpaper guide`) is the single source of truth for writing a wallpaper; README sends agents to it.
- `src/collectors/`, `src/providers/`: what the dashboard reads (system, agents, AI tools).
- `src/view/`: the tabs and boxes; `src/ui/`: drawing primitives.
- `src/wallpaper/`: drawn reels (`reels/*.bin`) and Luau scripts (`custom.rs`, the sandbox and its limits).
- `src/demo/`: the made-up data behind `--demo`.
- `tests/`: integration tests; `tests/golden/` holds fixtures (its README explains them).
- `scripts/`: demo recording, benchmarks, npm staging. `xtask/`: `cargo xtask update-prices`.

## Build and verify

```sh
TZ=UTC cargo test
cargo clippy --all-targets
cargo fmt
```

`.cargo/config.toml` forces `TZ=UTC` for cargo commands; keep it explicit
anyway when running tests. Snapshots: after an intended UI change,
`HOMETOP_BLESS=1 TZ=UTC cargo test --test golden` re-records the golden
fixtures (plain `HOMETOP_BLESS=1 TZ=UTC cargo test` also re-records the views'
expected frames); review the diff before committing. The same variable repacks the wallpaper reels from
`tests/fixtures/reels`: `HOMETOP_BLESS=1 TZ=UTC cargo test --lib wallpaper::reels`.

Run the three commands above before every commit. CI (`.github/workflows/ci.yml`)
runs them on macOS, Linux (musl, in `scripts/linux.sh`) and Windows for every
pull request.

## Conventions

- Conventional Commits for branches (`feat/<name>`) and commits (`type(scope): subject`, subject only).
- Code over comments: a comment carries only a why the code can't show (a platform quirk, a spec rule). Rename or extract instead of narrating.
- Add no clippy warnings, and fix them rather than suppressing them. The `chunks_exact` ones in `gpu.rs` and `sha256.rs` predate the current clippy.
- Keep dependencies lean: small things (PNG writing, sha256, the CLI parser) are hand-rolled.
- Screenshots and recordings come from `hometop --demo`, which reads nothing private: `scripts/record-demo.sh` re-records the README's assets.
- Text the user reads is plain, short and specific; keep README and `hometop --help` in step with the commands.
