//! The session box with a worktree selected: where it is, what it weighs, whether removing it
//! loses anything, and the command that removes it.

use ratatui::layout::Rect;

use crate::collectors::worktrees::Worktree;
use crate::core::format::{disk_size, span_text};
use crate::state::{State, Use, selected_worktree, uses};
use crate::ui::text::{printable, truncate, width_of, wrap};
use crate::view::agents::session::{
    Run, TITLE_CHROME_COLUMNS, bold, draw_runs, flexible, run, split_home,
};
use crate::view::boxes::Surface;
use crate::view::frame::{BoxTitle, Segment, draw_box_frame, superscript};
use crate::view::palette::{AMBER, GREEN, Inks, MUTED, TEAL, TEXT, WHITE, tool_color};

const PATH_ROWS: usize = 2;
/// Characters a shell reads as themselves, so a path made only of them needs no quotes.
const SHELL_PLAIN: &str = "/._-+@%:,=";

fn shell_word(path: &str) -> String {
    let plain = path
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || SHELL_PLAIN.contains(c));
    if plain && !path.is_empty() {
        path.to_string()
    } else {
        format!("'{}'", path.replace('\'', r"'\''"))
    }
}

fn labelled<'a>(label: &'static str, value: String, color: u32) -> Vec<Run<'a>> {
    vec![bold(label, WHITE), flexible(value, color)]
}

fn size_line(worktree: &Worktree, now: f64) -> Vec<Run<'static>> {
    let value = match (worktree.size_bytes, worktree.measured_at) {
        (Some(bytes), Some(at)) => format!(
            "{} · measured {} ago",
            disk_size(bytes),
            span_text(now - at, false)
        ),
        (Some(bytes), None) => disk_size(bytes),
        (None, _) => "measuring…".to_string(),
    };
    labelled("size ", value, TEXT)
}

fn commit_line(worktree: &Worktree, now: f64) -> Vec<Run<'static>> {
    match &worktree.last_commit {
        Some(commit) => labelled(
            "last commit ",
            format!(
                "{} ago · {}",
                span_text(now - commit.at_ms, false),
                printable(&commit.subject)
            ),
            TEXT,
        ),
        None => labelled("last commit ", "not read".to_string(), MUTED),
    }
}

fn changes_line(worktree: &Worktree) -> Vec<Run<'static>> {
    let (text, color) = match worktree.changes {
        Some(0) => ("clean".to_string(), TEXT),
        Some(1) => ("1 uncommitted change".to_string(), AMBER),
        Some(count) => (format!("{count} uncommitted changes"), AMBER),
        None => ("changes unknown".to_string(), MUTED),
    };
    vec![run(text, color)]
}

fn merged_line(worktree: &Worktree) -> Vec<Run<'static>> {
    let default = worktree.default_branch.as_deref().map(printable);
    let (text, color) = match (worktree.merged, default) {
        (Some(true), Some(default)) => (format!("merged into {default}"), GREEN),
        (Some(false), Some(default)) => (format!("not merged into {default}"), TEXT),
        _ => ("merge unknown".to_string(), MUTED),
    };
    vec![run(text, color)]
}

fn use_line(found: &Use) -> Vec<Run<'static>> {
    match found {
        Use::Agent { tool, title } => vec![
            run("in use by ", TEXT),
            run(tool.as_str(), tool_color(*tool)),
            flexible(format!(" · {}", printable(title)), TEXT),
        ],
        Use::Server { port } => vec![run(format!("dev server :{port}"), TEXT)],
    }
}

fn detail_rows(worktree: &Worktree, state: &State) -> Vec<Vec<Run<'static>>> {
    let mut rows = Vec::new();
    if worktree.missing {
        rows.push(vec![run("folder is gone", AMBER)]);
    } else {
        rows.push(size_line(worktree, state.now));
        rows.push(commit_line(worktree, state.now));
        rows.push(changes_line(worktree));
        rows.push(merged_line(worktree));
    }
    if worktree.locked {
        rows.push(vec![run("locked", AMBER)]);
    }
    rows.extend(uses(state, worktree).iter().map(use_line));
    rows
}

/// What removes it, run from anywhere: git needs the repo named, since the worktree may be gone.
fn remove_lines(worktree: &Worktree) -> Vec<String> {
    let git = format!("git -C {}", shell_word(&printable(&worktree.repo_root)));
    let path = shell_word(&printable(&worktree.path));
    let mut lines = Vec::new();
    if worktree.locked {
        lines.push(format!("locked · {git} worktree unlock {path}"));
    }
    if worktree.missing {
        lines.push(format!("remove: {git} worktree prune"));
    } else {
        lines.push(format!("remove: {git} worktree remove {path}"));
    }
    lines
}

fn title_label(worktree: &Worktree, room: i32) -> Vec<Segment<'static>> {
    let label = match &worktree.branch {
        Some(branch) => format!("{} · {}", printable(&worktree.repo), printable(branch)),
        None => printable(&worktree.repo).into_owned(),
    };
    vec![Segment::muted(truncate(&label, room.max(0)))]
}

pub(super) fn draw_worktree(
    out: &mut Surface,
    rect: Rect,
    number: u32,
    state: &State,
    look: &Inks,
) {
    let Some(worktree) = selected_worktree(state) else {
        return;
    };
    let name = "worktree";
    let room = i32::from(rect.width)
        - TITLE_CHROME_COLUMNS
        - i32::from(width_of(&superscript(number)))
        - i32::from(width_of(name));
    let title = BoxTitle {
        number: Some(number),
        name,
        right: title_label(worktree, room),
        accent: Some(TEAL),
        ..BoxTitle::default()
    };
    let inner = draw_box_frame(out.buf, rect, &title, look, out.clicks).rect;
    let (x, columns) = (i32::from(inner.x), i32::from(inner.width));
    let top = i32::from(inner.y);
    let rows = usize::from(inner.height);
    let draw_at = |out: &mut Surface, row: usize, runs: &[Run]| {
        draw_runs(out, x, top + row as i32, columns, runs, inner);
    };

    let bottom: Vec<String> = remove_lines(worktree)
        .iter()
        .flat_map(|line| wrap(line, columns))
        .collect();
    let bottom_rows = bottom.len().min(rows);
    for (row, part) in bottom[bottom.len() - bottom_rows..].iter().enumerate() {
        draw_at(out, rows - bottom_rows + row, &[run(part.as_str(), MUTED)]);
    }
    let (home_root, rest) = split_home(&worktree.path, &state.agents.home);
    let mut path = wrap(&printable(&format!("{home_root}{rest}")), columns);
    if path.len() > PATH_ROWS {
        let tail = path.split_off(PATH_ROWS - 1).join("");
        path.push(truncate(&tail, columns));
    }
    let above = rows - bottom_rows;
    let path_rows = path.len().min(above);
    for (row, part) in path.into_iter().take(path_rows).enumerate() {
        draw_at(out, row, &[run(part, WHITE)]);
    }
    let details = detail_rows(worktree, state);
    let room = above - path_rows;
    let lead = usize::from(room > details.len());
    for (row, runs) in details.iter().take(room - lead).enumerate() {
        draw_at(out, path_rows + lead + row, runs);
    }
}

#[cfg(test)]
mod tests {
    use ratatui::buffer::Buffer;

    use super::*;
    use crate::state::Selected;
    use crate::view::agents::fixtures::{FOUR, SIX, drawn, lines, with_agents, with_worktrees};
    use crate::view::palette::inks;

    fn on(path: &str) -> State {
        let mut state = with_worktrees(with_agents(SIX), FOUR);
        state.agents.selected = Some(Selected::Worktree {
            path: path.to_string(),
        });
        state
    }

    fn detail(state: &State, columns: u16) -> String {
        let buf: Buffer = drawn(columns, 14, |out, rect| {
            draw_worktree(out, rect, 2, state, inks())
        });
        lines(&buf).join("\n")
    }

    const RUST: &str = "/Users/octo/.worktrees/hometop/feat-rust";
    const INFRA: &str = "/Users/octo/work/infra";
    const GONE: &str = "/Users/octo/.worktrees/referenta/fix-images";

    #[test]
    fn the_title_names_repo_and_branch() {
        let screen = detail(&on(RUST), 90);
        assert!(screen.contains("²worktree"), "{screen}");
        assert!(screen.contains("hometop · feat/agents-tab"), "{screen}");
    }

    #[test]
    fn the_facts_are_listed() {
        let screen = detail(&on(RUST), 90);
        for line in [
            "~/.worktrees/hometop/feat-rust",
            "size 19 GB · measured 4m ago",
            "last commit 9h ago · wire the worktrees box",
            "clean",
            "not merged into main",
        ] {
            assert!(screen.contains(line), "{line}\n{screen}");
        }
    }

    #[test]
    fn the_remove_line_names_the_path() {
        let screen = detail(&on(RUST), 160);
        assert!(
            screen.contains(
                "remove: git -C /Users/octo/Documents/Projects/hometop worktree remove /Users/octo/.worktrees/hometop/feat-rust"
            ),
            "{screen}"
        );
    }

    #[test]
    fn changes_and_uses_are_shown() {
        let screen = detail(&on(INFRA), 90);
        assert!(screen.contains("4 uncommitted changes"), "{screen}");
        assert!(
            screen.contains("in use by claude · move state to s3"),
            "{screen}"
        );
    }

    #[test]
    fn a_missing_worktree_suggests_prune() {
        let screen = detail(&on(GONE), 120);
        assert!(screen.contains("folder is gone"), "{screen}");
        assert!(
            screen.contains("git -C /Users/octo/Documents/Projects/referenta worktree prune"),
            "{screen}"
        );
        assert!(!screen.contains("worktree remove"), "{screen}");
    }

    #[test]
    fn a_locked_missing_worktree_says_unlock_first() {
        let mut state = on(GONE);
        let gone = state.worktrees.iter_mut().find(|w| w.path == GONE).unwrap();
        gone.locked = true;
        let screen = detail(&state, 160);
        assert!(
            screen.contains(&format!(
                "locked · git -C /Users/octo/Documents/Projects/referenta worktree unlock {GONE}"
            )),
            "{screen}"
        );
    }

    #[test]
    fn unknown_facts_read_unknown() {
        let mut state = on(RUST);
        let rust = state.worktrees.iter_mut().find(|w| w.path == RUST).unwrap();
        rust.changes = None;
        rust.merged = None;
        rust.size_bytes = None;
        let screen = detail(&state, 90);
        for line in ["changes unknown", "merge unknown", "measuring…"] {
            assert!(screen.contains(line), "{line}\n{screen}");
        }
    }

    #[test]
    fn a_path_with_a_space_is_quoted() {
        let mut state = on(RUST);
        let rust = state.worktrees.iter_mut().find(|w| w.path == RUST).unwrap();
        rust.path = "/tmp/with space".into();
        state.agents.selected = Some(Selected::Worktree {
            path: "/tmp/with space".into(),
        });
        let screen = detail(&state, 160);
        assert!(
            screen.contains("worktree remove '/tmp/with space'"),
            "{screen}"
        );
    }
}
