//! Lines of coloured runs that give way, cheapest first, so the rest of a line still fits.

use std::borrow::Cow;

use ratatui::layout::Rect;

use crate::collectors::agents::model::ToolCall;
use crate::ui::text::{printable, text, truncate, width_of};
use crate::view::boxes::Surface;
use crate::view::palette::ink;

const TOOL_NAME_COLUMNS: i32 = 24;
/// Arguments give way before tool names.
const ARGUMENT_CUT: u8 = 0;
const NAME_CUT: u8 = 1;
/// A run cut narrower than this is left out: a lone `…` says nothing.
const MIN_CUT_COLUMNS: i32 = 2;

/// A run of text in one colour. Runs that may be cut give way, lowest `cut` first, so the runs
/// after them still fit.
pub(super) struct Run<'a> {
    pub(super) text: Cow<'a, str>,
    pub(super) color: u32,
    bold: bool,
    cut: Option<u8>,
}

pub(super) fn run<'a>(text: impl Into<Cow<'a, str>>, color: u32) -> Run<'a> {
    Run {
        text: text.into(),
        color,
        bold: false,
        cut: None,
    }
}

pub(super) fn bold<'a>(text: impl Into<Cow<'a, str>>, color: u32) -> Run<'a> {
    Run {
        bold: true,
        ..run(text, color)
    }
}

pub(super) fn flexible<'a>(text: impl Into<Cow<'a, str>>, color: u32) -> Run<'a> {
    Run {
        cut: Some(ARGUMENT_CUT),
        ..run(text, color)
    }
}

pub(super) fn width(text: &str) -> i32 {
    i32::from(width_of(text))
}

pub(super) fn runs_width(runs: &[Run]) -> i32 {
    runs.iter().map(|run| width(&run.text)).sum()
}

/// Each run's text, cut so all of them fit in `columns` where cutting can make them fit.
fn fitted<'a>(runs: &'a [Run], columns: i32) -> Vec<Cow<'a, str>> {
    let mut widths: Vec<i32> = runs.iter().map(|run| width(&run.text)).collect();
    let mut over = widths.iter().sum::<i32>() - columns;
    let mut order: Vec<usize> = (0..runs.len())
        .filter(|&at| runs[at].cut.is_some())
        .collect();
    order.sort_by_key(|&at| runs[at].cut);
    for at in order {
        if over <= 0 {
            break;
        }
        let cut = over.min(widths[at]);
        widths[at] -= cut;
        over -= cut;
    }
    runs.iter()
        .zip(widths)
        .map(|(run, columns)| {
            if columns >= width(&run.text) {
                Cow::Borrowed(run.text.as_ref())
            } else if columns < MIN_CUT_COLUMNS {
                Cow::Borrowed("")
            } else {
                Cow::Owned(truncate(&run.text, columns))
            }
        })
        .collect()
}

/// Draws `runs` from `x` within `columns` on `background`; returns the column after the last.
pub(super) fn draw_runs(
    out: &mut Surface,
    (x, y): (i32, i32),
    columns: i32,
    runs: &[Run],
    clip: Rect,
    background: u32,
) -> i32 {
    let mut cursor = x;
    for (run, shown) in runs.iter().zip(fitted(runs, columns)) {
        let ink = ink(run.color, background, run.bold, false);
        cursor = text(out.buf, cursor, y, &shown, &ink, Some(clip));
    }
    cursor
}

/// A tool call as its name and argument, the argument giving way first.
pub(super) fn call_runs<'a>(call: &'a ToolCall, name: u32, arg: u32) -> Vec<Run<'a>> {
    let mut runs = vec![Run {
        cut: Some(NAME_CUT),
        ..run(truncate(&printable(&call.name), TOOL_NAME_COLUMNS), name)
    }];
    if let Some(argument) = call.arg.as_deref().filter(|arg| !arg.is_empty()) {
        runs.push(flexible(format!(" {}", printable(argument)), arg));
    }
    runs
}

/// `cwd` as `~` and the path below it when it is under `home`, else as the empty root and `cwd`.
pub(crate) fn split_home<'a>(cwd: &'a str, home: &str) -> (&'static str, &'a str) {
    let home = home.trim_end_matches(std::path::is_separator);
    let in_home = cwd.strip_prefix(home).filter(|rest| {
        !home.is_empty() && (rest.is_empty() || rest.starts_with(std::path::is_separator))
    });
    match in_home {
        Some(rest) => ("~", rest),
        None => ("", cwd),
    }
}

/// `path` with `home` written as `~`, made printable.
pub(crate) fn home_path(path: &str, home: &str) -> String {
    let path = printable(path);
    let (root, rest) = split_home(&path, home);
    format!("{root}{rest}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_home_folder_reads_as_a_tilde() {
        assert_eq!(split_home("/Users/octo/x", "/Users/octo"), ("~", "/x"));
        assert_eq!(split_home("/Users/octo", "/Users/octo/"), ("~", ""));
        assert_eq!(
            split_home("/Users/octopus/x", "/Users/octo"),
            ("", "/Users/octopus/x")
        );
        assert_eq!(split_home("/x", ""), ("", "/x"));
        let below = format!("/h{}x", std::path::MAIN_SEPARATOR);
        let home = format!("/h{}", std::path::MAIN_SEPARATOR);
        assert_eq!(split_home(&below, &home), ("~", &below[2..]));
    }

    #[test]
    fn arguments_give_way_before_names() {
        let runs = [
            run("Bash", 0),
            flexible(" cargo test --release", 0),
            run(" · 4m", 0),
        ];
        let shown = fitted(&runs, 16);
        assert_eq!(shown[0], "Bash");
        assert_eq!(shown[2], " · 4m");
        assert_eq!(width(&shown[1]), 7);
    }
}
