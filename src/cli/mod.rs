//! The command line: the dashboard, or a command that prints and exits, which works without a
//! terminal so scripts and agents can run it.

mod wallpaper;

use std::io::Write;
use std::path::PathBuf;

use crate::app::Source;
use crate::config::config_path;
use crate::core::paths::Env;

pub const HELP: &str = "\
hometop: a home dashboard for your terminal

Usage:
  hometop                              Open the dashboard
  hometop --demo                       Open it on made-up data
  hometop -v, --version                Print the version
  hometop -h, --help                   Print this help

  hometop config path                  Print where settings are saved

  hometop wallpaper list [--json]      List the wallpapers, built in and your own
  hometop wallpaper dir                Print the folder your own wallpapers go in
  hometop wallpaper new <name>         Start a wallpaper script from a template
  hometop wallpaper check <name|path>  Run a script as hometop would; fails if it would be stopped
  hometop wallpaper preview <id|name|path> [--at SECONDS] [--width COLUMNS] [--png FILE]
                                       Draw a frame here, or into a PNG image
  hometop wallpaper set <id>           Make it the wallpaper
  hometop wallpaper guide              Everything an agent needs to write a wallpaper
";

/// What the command line asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Parsed {
    Dashboard(Source),
    Run(Command),
}

/// A command that prints and exits.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Version,
    Help,
    ConfigPath,
    WallpaperList { json: bool },
    WallpaperDir,
    WallpaperNew(String),
    WallpaperCheck(String),
    WallpaperPreview(Preview),
    WallpaperSet(String),
    WallpaperGuide,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Preview {
    pub target: String,
    pub at: f64,
    /// The window's width in terminal columns.
    pub columns: u16,
    pub png: Option<PathBuf>,
}

/// The window's width in a 120-column terminal, which previews and checks paint for.
pub const DEFAULT_COLUMNS: u16 = 116;
const MAX_COLUMNS: u16 = 1000;
/// Previews replay every frame up to `--at`, so a script that keeps state looks as it would.
pub const MAX_AT_SECONDS: f64 = 600.0;

/// The arguments after the program's name.
pub fn parse(args: &[String]) -> Result<Parsed, String> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let command = match args.as_slice() {
        [] => return Ok(Parsed::Dashboard(Source::Live)),
        ["--demo"] => return Ok(Parsed::Dashboard(Source::Demo)),
        ["-v" | "--version"] => Command::Version,
        _ if args.iter().any(|arg| matches!(*arg, "-h" | "--help")) => Command::Help,
        ["help"] => Command::Help,
        ["config", "path"] => Command::ConfigPath,
        ["config", rest @ ..] => return Err(unknown("config", rest, "path")),
        ["wallpaper", rest @ ..] => parse_wallpaper(rest)?,
        [flag @ ("--demo" | "-v" | "--version"), extra, ..] => {
            return Err(format!("{flag} takes nothing else, not '{extra}'"));
        }
        [first, ..] if first.starts_with('-') => {
            return Err(format!("unknown option '{first}'"));
        }
        [first, ..] => return Err(format!("unknown command '{first}'")),
    };
    Ok(Parsed::Run(command))
}

const WALLPAPER_COMMANDS: &str = "list, dir, new, check, preview, set or guide";

fn parse_wallpaper(args: &[&str]) -> Result<Command, String> {
    Ok(match args {
        ["list"] => Command::WallpaperList { json: false },
        ["list", "--json"] => Command::WallpaperList { json: true },
        ["dir"] => Command::WallpaperDir,
        ["guide"] => Command::WallpaperGuide,
        ["new", name] => Command::WallpaperNew(name.to_string()),
        ["check", target] => Command::WallpaperCheck(target.to_string()),
        ["set", id] => Command::WallpaperSet(id.to_string()),
        ["preview", rest @ ..] => Command::WallpaperPreview(parse_preview(rest)?),
        [verb @ ("new" | "check" | "set")] => {
            let what = if *verb == "set" { "an id" } else { "a name" };
            return Err(format!("wallpaper {verb} needs {what}"));
        }
        [
            verb @ ("new" | "check" | "set" | "list" | "dir" | "guide"),
            _,
            extra,
            ..,
        ]
        | [verb @ ("list" | "dir" | "guide"), extra, ..] => {
            return Err(format!("wallpaper {verb}: unexpected '{extra}'"));
        }
        rest => return Err(unknown("wallpaper", rest, WALLPAPER_COMMANDS)),
    })
}

fn unknown(group: &str, rest: &[&str], expected: &str) -> String {
    match rest.first() {
        Some(verb) => format!("unknown {group} command '{verb}'; it takes {expected}"),
        None => format!("{group} needs a command: {expected}"),
    }
}

fn parse_preview(args: &[&str]) -> Result<Preview, String> {
    let mut target = None;
    let mut at = 0.0;
    let mut columns = DEFAULT_COLUMNS;
    let mut png = None;
    let mut rest = args.iter();
    while let Some(&arg) = rest.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value)),
            _ => (arg, None),
        };
        let mut value = || {
            inline
                .or_else(|| rest.next().copied())
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match flag {
            "--at" => at = seconds(value()?)?,
            "--width" => columns = width(value()?)?,
            "--png" => png = Some(PathBuf::from(value()?)),
            _ if flag.starts_with('-') => {
                return Err(format!("wallpaper preview: unknown option '{flag}'"));
            }
            _ if target.is_none() => target = Some(arg.to_string()),
            _ => return Err(format!("wallpaper preview: unexpected '{arg}'")),
        }
    }
    let target = target.ok_or("wallpaper preview needs an id, a name or a path")?;
    Ok(Preview {
        target,
        at,
        columns,
        png,
    })
}

fn seconds(text: &str) -> Result<f64, String> {
    match text.parse::<f64>() {
        Ok(at) if (0.0..=MAX_AT_SECONDS).contains(&at) => Ok(at),
        _ => Err(format!(
            "--at takes seconds from 0 to {MAX_AT_SECONDS}, not '{text}'"
        )),
    }
}

fn width(text: &str) -> Result<u16, String> {
    match text.parse::<u16>() {
        Ok(columns) if (2..=MAX_COLUMNS).contains(&columns) => Ok(columns),
        _ => Err(format!(
            "--width takes columns from 2 to {MAX_COLUMNS}, not '{text}'"
        )),
    }
}

/// Runs `command`, printing to `out`; an error is what to tell the user.
pub fn run(command: Command, env: &Env, out: &mut dyn Write) -> Result<(), String> {
    match command {
        Command::Version => writeln!(out, "{}", crate::VERSION).map_err(write_failed),
        Command::Help => out.write_all(HELP.as_bytes()).map_err(write_failed),
        Command::ConfigPath => {
            writeln!(out, "{}", config_path(env).display()).map_err(write_failed)
        }
        Command::WallpaperList { json } => wallpaper::list(env, json, out),
        Command::WallpaperDir => wallpaper::dir(env, out),
        Command::WallpaperNew(name) => wallpaper::new(env, &name, out),
        Command::WallpaperCheck(target) => wallpaper::check(env, &target, out),
        Command::WallpaperPreview(preview) => wallpaper::preview(env, &preview, out),
        Command::WallpaperSet(id) => wallpaper::set(env, &id, out),
        Command::WallpaperGuide => wallpaper::guide(env, out),
    }
    .map_err(|error| printable(&error))
}

/// `text` with every control character but the line break shown as U+FFFD, so a script's name
/// or error can't send the terminal escape sequences.
pub fn printable(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_control() && c != '\n' {
                '\u{fffd}'
            } else {
                c
            }
        })
        .collect()
}

fn write_failed(error: std::io::Error) -> String {
    format!("can't write the output: {error}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Result<Parsed, String> {
        let args: Vec<String> = line.split_whitespace().map(str::to_string).collect();
        parse(&args)
    }

    fn command(line: &str) -> Command {
        match parsed(line) {
            Ok(Parsed::Run(command)) => command,
            other => panic!("{line}: {other:?}"),
        }
    }

    fn error(line: &str) -> String {
        parsed(line).expect_err(line)
    }

    #[test]
    fn control_characters_never_reach_the_terminal() {
        assert_eq!(
            printable("a\x1b]0;x\x07b\nc\u{9b}"),
            "a\u{fffd}]0;x\u{fffd}b\nc\u{fffd}"
        );
    }

    #[test]
    fn no_arguments_or_demo_open_the_dashboard() {
        assert_eq!(parsed(""), Ok(Parsed::Dashboard(Source::Live)));
        assert_eq!(parsed("--demo"), Ok(Parsed::Dashboard(Source::Demo)));
    }

    #[test]
    fn version_and_help_have_short_and_long_flags() {
        assert_eq!(command("-v"), Command::Version);
        assert_eq!(command("--version"), Command::Version);
        assert_eq!(command("-h"), Command::Help);
        assert_eq!(command("--help"), Command::Help);
        assert_eq!(command("help"), Command::Help);
        assert_eq!(command("wallpaper preview --help"), Command::Help);
    }

    #[test]
    fn every_command_parses() {
        assert_eq!(command("config path"), Command::ConfigPath);
        assert_eq!(
            command("wallpaper list"),
            Command::WallpaperList { json: false }
        );
        assert_eq!(
            command("wallpaper list --json"),
            Command::WallpaperList { json: true }
        );
        assert_eq!(command("wallpaper dir"), Command::WallpaperDir);
        assert_eq!(command("wallpaper guide"), Command::WallpaperGuide);
        assert_eq!(
            command("wallpaper new dusk"),
            Command::WallpaperNew("dusk".into())
        );
        assert_eq!(
            command("wallpaper check ./a.luau"),
            Command::WallpaperCheck("./a.luau".into())
        );
        assert_eq!(
            command("wallpaper set custom:dusk"),
            Command::WallpaperSet("custom:dusk".into())
        );
    }

    #[test]
    fn preview_takes_its_options_in_any_order_with_or_without_an_equals_sign() {
        assert_eq!(
            command("wallpaper preview zip"),
            Command::WallpaperPreview(Preview {
                target: "zip".into(),
                at: 0.0,
                columns: DEFAULT_COLUMNS,
                png: None,
            })
        );
        assert_eq!(
            command("wallpaper preview --at 2.5 dusk --png=out.png --width 87"),
            Command::WallpaperPreview(Preview {
                target: "dusk".into(),
                at: 2.5,
                columns: 87,
                png: Some(PathBuf::from("out.png")),
            })
        );
    }

    #[test]
    fn mistakes_say_what_went_wrong() {
        assert_eq!(error("--nope"), "unknown option '--nope'");
        assert_eq!(
            error("--demo --nope"),
            "--demo takes nothing else, not '--nope'"
        );
        assert_eq!(error("frobnicate"), "unknown command 'frobnicate'");
        assert_eq!(error("config"), "config needs a command: path");
        assert_eq!(
            error("wallpaper"),
            "wallpaper needs a command: list, dir, new, check, preview, set or guide"
        );
        assert_eq!(
            error("wallpaper paint"),
            "unknown wallpaper command 'paint'; it takes list, dir, new, check, preview, set or guide"
        );
        assert_eq!(error("wallpaper new"), "wallpaper new needs a name");
        assert_eq!(error("wallpaper set"), "wallpaper set needs an id");
        assert_eq!(error("wallpaper new a b"), "wallpaper new: unexpected 'b'");
        assert_eq!(
            error("wallpaper list --yaml"),
            "wallpaper list: unexpected '--yaml'"
        );
        assert_eq!(
            error("wallpaper preview"),
            "wallpaper preview needs an id, a name or a path"
        );
        assert_eq!(
            error("wallpaper preview a b"),
            "wallpaper preview: unexpected 'b'"
        );
        assert_eq!(error("wallpaper preview a --at"), "--at needs a value");
        assert_eq!(
            error("wallpaper preview a --at soon"),
            "--at takes seconds from 0 to 600, not 'soon'"
        );
        assert_eq!(
            error("wallpaper preview a --width 1"),
            "--width takes columns from 2 to 1000, not '1'"
        );
        assert_eq!(
            error("wallpaper preview a --fast"),
            "wallpaper preview: unknown option '--fast'"
        );
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        fn preview() -> impl Strategy<Value = Preview> {
            (
                "[a-z][a-z0-9./]{0,6}",
                prop_oneof![Just(0.0), Just(MAX_AT_SECONDS), 0.0..=MAX_AT_SECONDS],
                2..=MAX_COLUMNS,
                prop::option::of("[a-z][a-z0-9./ ]{0,6}"),
            )
                .prop_map(|(target, at, columns, png)| Preview {
                    target,
                    at,
                    columns,
                    png: png.map(PathBuf::from),
                })
        }

        proptest! {
            #[test]
            fn a_preview_written_out_in_any_order_and_flag_form_parses_back(
                preview in preview(),
                order in Just((0..4).collect::<Vec<usize>>()).prop_shuffle(),
                inline in [any::<bool>(), any::<bool>(), any::<bool>()],
            ) {
                let flag = |name: &str, value: String, inline: bool| {
                    if inline { vec![format!("{name}={value}")] } else { vec![name.to_string(), value] }
                };
                let mut parts = [
                    vec![preview.target.clone()],
                    flag("--at", preview.at.to_string(), inline[0]),
                    flag("--width", preview.columns.to_string(), inline[1]),
                    preview.png.as_ref().map_or_else(Vec::new, |png| flag("--png", png.display().to_string(), inline[2])),
                ];
                let mut args = vec!["wallpaper".to_string(), "preview".to_string()];
                for at in order {
                    args.append(&mut parts[at]);
                }
                prop_assert_eq!(parse(&args), Ok(Parsed::Run(Command::WallpaperPreview(preview))));
            }

            #[test]
            fn any_command_line_parses_or_says_why_without_panicking(
                args in prop::collection::vec(
                    prop::sample::select(vec![
                        "wallpaper", "preview", "list", "--json", "new", "check", "set", "dir", "guide",
                        "config", "path", "help", "-h", "--help", "-v", "--version", "--demo",
                        "--at", "--at=", "--at=601", "--at=nan", "--width", "--width=1", "--width=1000",
                        "--png", "--png=x.png", "-x", "x", "5", "-1",
                    ]),
                    0..6,
                ),
            ) {
                let args: Vec<String> = args.into_iter().map(str::to_string).collect();
                if let Err(error) = parse(&args) {
                    prop_assert!(!error.is_empty());
                }
            }

            #[test]
            fn printable_text_keeps_every_character_but_the_controls(text in "[a\n\r\t\u{1b}\u{7f}\u{85}é😀]{0,12}") {
                let shown = printable(&text);
                prop_assert_eq!(shown.chars().count(), text.chars().count());
                for (before, after) in text.chars().zip(shown.chars()) {
                    let kept = !before.is_control() || before == '\n';
                    prop_assert_eq!(after, if kept { before } else { '\u{fffd}' });
                }
            }
        }
    }
}
