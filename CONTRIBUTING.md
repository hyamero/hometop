# Contributing to hometop

Thanks for helping. Bug reports, ideas, wallpapers and pull requests are all
welcome. By taking part you agree to the [Code of Conduct](CODE_OF_CONDUCT.md).

## Reporting a bug or asking for a feature

Open an [issue](https://github.com/hyamero/hometop/issues/new/choose). For a
bug, include `hometop -v`, your OS and terminal, and what you saw. A screenshot
helps; `hometop --demo` shows the same screens without your own data. Report
security problems privately instead, as [SECURITY.md](SECURITY.md) explains.

For anything bigger than a small fix, open an issue first so we can agree on the
shape before you spend time on it.

## Setting up

You need [Rust](https://rustup.rs) 1.95 or newer. Docker is optional, for the
Linux build.

Fork the repository on GitHub, then clone your fork and open your pull request
from a branch on it:

```sh
git clone https://github.com/<you>/hometop
cd hometop
cargo build --release && target/release/hometop          # your own data
target/release/hometop --demo                            # made-up data
```

`.cargo/config.toml` sets `TZ=UTC` for every cargo command, because the golden
fixtures were recorded in UTC. That makes `cargo run` show a UTC clock; run the
built binary to see your own.

## Before you open a pull request

```sh
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test
```

- **Screens:** after an intended change to what hometop draws, re-record the
  snapshots with `HOMETOP_BLESS=1 cargo test` and review the diff. The fixtures
  are explained in [tests/golden/README.md](tests/golden/README.md).
- **Linux:** `scripts/linux.sh --arch aarch64 cargo test` runs the tests in the
  same static musl build the release uses. Use `--arch x86_64` for Intel.
- **README media:** `scripts/record-demo.sh` re-records the demo and screenshots
  from `--demo`. It needs vhs, ffmpeg, gif2webp and JetBrains Mono.
- **Dependencies:** keep them few. After adding or updating one, regenerate the
  notices with `cargo about generate about.hbs -o THIRD_PARTY_NOTICES` (install
  with `cargo install cargo-about --locked --features cli`); a test fails while
  the file is out of date.
- **Prices:** `cargo xtask update-prices` refreshes `data/prices.json` from
  LiteLLM.

## Style

- Commits and branch names follow
  [Conventional Commits](https://www.conventionalcommits.org): `fix(agents):
  keep the picked row when sessions reorder`, on a branch like `fix/<name>`.
- Prefer clear names and small functions to comments. A comment explains only a
  why the code can't show, such as a platform quirk.
- Fix clippy warnings rather than silencing them.
- Text people read in the app is plain, short and specific. Keep the README and
  `hometop --help` in step with the commands.

Pull requests are rebase-merged, so each of your commits lands on `main` as it
is. Make every commit a Conventional Commit that builds and passes the tests,
and fold fix-ups into the commit they fix before asking for review. Say in the
description what changed and why.

## Working with a coding agent

[AGENTS.md](AGENTS.md) maps the code and the checks for agents working on
hometop. To make a wallpaper rather than change hometop, see
[docs/wallpapers.md](docs/wallpapers.md).

## License

Contributions are licensed under [Apache-2.0](LICENSE), as the project is.
