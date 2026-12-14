//! The Agents tab: the running sessions and the selected one, plan limits, and token history.

pub mod glance;
mod history;
mod limits;
mod list;
mod server;
mod servers;
mod session;
mod worktree;
mod worktrees;

use ratatui::layout::Rect;

use crate::core::types::ToolId;
use crate::state::{
    State, selected_server, selected_worktree, server_order, visible_tools, worktree_order,
};
use crate::view::ai::{ModelRow, model_rows};
use crate::view::boxes::{BoxSize, BoxViews, GAP, Rows, Surface};
use crate::view::palette::Inks;

const LEFT_MIN_COLUMNS: i32 = 34;
const LEFT_MAX_COLUMNS: i32 = 48;
/// What a 60-column screen leaves beside a list at its narrowest.
const SESSION_MIN_COLUMNS: i32 = 23;
/// Room for a model name such as `claude-sonnet-5-5` beside its 30-day tokens and cost.
const HISTORY_MIN_COLUMNS: i32 = 37;
/// Room for the list's groups and the session's state, context, tokens and a few calls; the
/// sessions row starts here and shares spare rows with the row below.
const SESSIONS_MIN_ROWS: i32 = 11;
const HISTORY_MIN_ROWS: i32 = 6;
/// The limits and history row stops growing here, so spare rows go to the sessions above it.
const BOTTOM_MAX_ROWS: i32 = 12;

/// The left box's width in a row `columns` wide: a third, between its min and max widths. Each
/// box's weight is its width, so the boxes get exactly these widths.
fn left_weight(columns: i32) -> Option<i32> {
    Some(((columns - i32::from(GAP)) / 3).clamp(LEFT_MIN_COLUMNS, LEFT_MAX_COLUMNS))
}

/// Servers take the odd column of their row: at 80 columns that is what keeps their stale mark.
fn servers_weight(columns: i32) -> Option<i32> {
    Some((columns - i32::from(GAP) - worktrees_weight(columns).unwrap_or(1)).max(1))
}

fn worktrees_weight(columns: i32) -> Option<i32> {
    Some(((columns - i32::from(GAP)) / 2).max(1))
}

fn right_weight(columns: i32) -> Option<i32> {
    let left = left_weight(columns).unwrap_or(LEFT_MIN_COLUMNS);
    Some((columns - i32::from(GAP) - left).max(1))
}

pub struct Agents<'a> {
    state: &'a State,
    tools: Vec<ToolId>,
    models: Vec<ModelRow>,
    look: &'a Inks,
}

impl<'a> Agents<'a> {
    pub fn new(state: &'a State, look: &'a Inks) -> Agents<'a> {
        let tools = visible_tools(state);
        let models = model_rows(state, &tools);
        Agents {
            state,
            tools,
            models,
            look,
        }
    }
}

impl BoxViews for Agents<'_> {
    fn size(&self, id: &str, columns: i32) -> Option<BoxSize> {
        let size = match id {
            "agents" => BoxSize {
                min_rows: SESSIONS_MIN_ROWS,
                min_columns: LEFT_MIN_COLUMNS,
                rows: Rows::Grow,
                max_rows: None,
                weight: left_weight(columns),
            },
            "session" => BoxSize {
                min_rows: SESSIONS_MIN_ROWS,
                min_columns: SESSION_MIN_COLUMNS,
                rows: Rows::Grow,
                max_rows: None,
                weight: right_weight(columns),
            },
            "servers" => BoxSize {
                min_rows: servers::MIN_ROWS,
                min_columns: LEFT_MIN_COLUMNS,
                rows: Rows::Fixed(servers::servers_rows(server_order(self.state).len())),
                max_rows: Some(servers::MAX_ROWS),
                weight: servers_weight(columns),
            },
            "worktrees" => BoxSize {
                min_rows: worktrees::MIN_ROWS,
                min_columns: LEFT_MIN_COLUMNS,
                rows: Rows::Fixed(worktrees::worktrees_rows(worktree_order(self.state).len())),
                max_rows: Some(worktrees::MAX_ROWS),
                weight: worktrees_weight(columns),
            },
            "limits" => BoxSize {
                min_rows: limits::MIN_ROWS,
                min_columns: LEFT_MIN_COLUMNS,
                rows: Rows::Grow,
                max_rows: Some(
                    limits::limits_rows(self.state, &self.tools, columns).min(BOTTOM_MAX_ROWS),
                ),
                weight: left_weight(columns),
            },
            "history" => BoxSize {
                min_rows: HISTORY_MIN_ROWS,
                min_columns: HISTORY_MIN_COLUMNS,
                rows: Rows::Grow,
                max_rows: Some(BOTTOM_MAX_ROWS),
                weight: right_weight(columns),
            },
            _ => return None,
        };
        Some(size)
    }

    fn draw(&self, id: &str, rect: Rect, number: u32, out: &mut Surface) {
        let (state, look) = (self.state, self.look);
        match id {
            "agents" => list::draw_list(out, rect, number, state, look),
            "session" if selected_worktree(state).is_some() => {
                worktree::draw_worktree(out, rect, number, state, look)
            }
            "session" if selected_server(state).is_some() => {
                server::draw_server(out, rect, number, state, look)
            }
            "session" => session::draw_session(out, rect, number, state, &self.tools, look),
            "servers" => servers::draw_servers(out, rect, number, state, look),
            "worktrees" => worktrees::draw_worktrees(out, rect, number, state, look),
            "limits" => limits::draw_limits(out, rect, number, state, &self.tools, look),
            "history" => history::draw_history(out, rect, number, state, &self.models, look),
            _ => {}
        }
    }
}

#[cfg(test)]
pub(super) mod fixtures {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;

    use crate::state::{State, fixture_state};
    use crate::ui::screen::Screen;
    use crate::view::boxes::Surface;
    use crate::view::clicks::Clicks;
    use crate::view::hover::Hover;

    pub const SIX: &str = include_str!("../../../tests/fixtures/agents/snapshots/six.json");
    pub const FOUR: &str = include_str!("../../../tests/fixtures/worktrees/four.json");
    pub const EACH_TOOL: &str =
        include_str!("../../../tests/fixtures/agents/snapshots/each-tool.json");

    /// The golden fixture state with `snapshot` (a `tests/fixtures/agents/snapshots` file) recorded.
    pub fn with_agents(snapshot: &str) -> State {
        let mut state = fixture_state();
        state.agents.snapshot = Some(serde_json::from_str(snapshot).expect("an agents snapshot"));
        state
    }

    /// `state` with `list` (a `tests/fixtures/worktrees` file) as its worktrees.
    pub fn with_worktrees(mut state: State, list: &str) -> State {
        state.worktrees = serde_json::from_str(list).expect("a worktrees list");
        state
    }

    /// A box drawn alone into a buffer its size.
    pub fn drawn(columns: u16, rows: u16, draw: impl FnOnce(&mut Surface, Rect)) -> Buffer {
        let mut buf = Buffer::empty(Rect::new(0, 0, columns, rows));
        let (mut clicks, mut hover) = (Clicks::default(), Hover::default());
        let mut out = Surface {
            buf: &mut buf,
            clicks: &mut clicks,
            hover: &mut hover,
            greeted: false,
            proc_offset: None,
            window: None,
        };
        let rect = out.buf.area;
        draw(&mut out, rect);
        buf
    }

    pub fn lines(buf: &Buffer) -> Vec<String> {
        Screen::from_buffer(buf).text
    }

    /// The row and column `needle` starts at, first row first.
    pub fn find(buf: &Buffer, needle: &str) -> Option<(u16, u16)> {
        lines(buf).iter().enumerate().find_map(|(y, line)| {
            let at = line.find(needle)?;
            Some((crate::view::testing::column_of(line, at), y as u16))
        })
    }
}

#[cfg(test)]
mod tests {
    use ratatui::buffer::Buffer;

    use super::fixtures::{EACH_TOOL, SIX, with_agents};
    use crate::collectors::agents::model::AgentState;
    use crate::state::{Selected, State, agent_order};
    use crate::ui::screen::Screen;
    use crate::view::palette::AMBER;
    use crate::view::testing::App;

    fn selected(app: &App) -> Option<&str> {
        match app.state.agents.selected.as_ref()? {
            Selected::Session(id) => Some(id),
            Selected::Server { .. } | Selected::Worktree { .. } => None,
        }
    }

    fn agents_tab(state: State) -> App {
        let mut state = state;
        state.tab = 2;
        App::open(state, 120, 40)
    }

    #[test]
    fn the_badge_counts_needs_you_on_every_tab() {
        for tab in 0..3 {
            let mut state = with_agents(SIX);
            state.tab = tab;
            let app = App::open(state, 120, 40);
            let header = &app.screen()[0];
            assert!(header.contains("Agents 2"), "tab {tab}: {header}");
            let (x, y) = app.find("Agents 2").expect("the badge");
            assert_eq!(app.fg(x + 7, y), Some(AMBER), "tab {tab}");
        }
    }

    #[test]
    fn no_badge_when_nothing_needs_you() {
        let mut state = with_agents(SIX);
        let snapshot = state.agents.snapshot.as_mut().expect("a snapshot");
        snapshot
            .sessions
            .retain(|session| !matches!(session.state, AgentState::Approve | AgentState::YourTurn));
        assert!(!snapshot.sessions.is_empty());
        for state in [state, crate::state::fixture_state()] {
            let header = App::open(state, 120, 40).screen()[0].clone();
            let after = header.split("Agents").nth(1).expect("the Agents tab");
            let next = after.chars().nth(1);
            let marked = next.is_some_and(|ch| ch.is_ascii_digit() || ch == '!');
            assert!(!marked, "{header}");
            assert!(!header.contains("Agents !"), "{header}");
        }
    }

    #[test]
    fn k_and_j_move_the_selection() {
        let mut app = agents_tab(with_agents(SIX));
        let order: Vec<String> = agent_order(&app.state)
            .iter()
            .map(|session| session.id.clone())
            .collect();
        app.press("j");
        assert_eq!(selected(&app), Some(order[1].as_str()));
        app.press("down");
        assert_eq!(selected(&app), Some(order[2].as_str()));
        app.press("k");
        assert_eq!(selected(&app), Some(order[1].as_str()));
        app.press("up");
        assert_eq!(selected(&app), Some(order[0].as_str()));
        let row = app.find("dotfiles").expect("the dotfiles row").1;
        assert!(!app.screen()[usize::from(row)].contains('▸'));
        app.press("j");
        assert!(app.screen()[usize::from(row)].contains('▸'));
    }

    #[test]
    fn home_and_end_jump() {
        let mut app = agents_tab(with_agents(SIX));
        app.press("end");
        assert_eq!(
            app.state.agents.selected,
            Some(Selected::Server {
                pid: 1412,
                port: 54321
            })
        );
        app.press("home");
        assert_eq!(selected(&app), Some("claude:a1"));
    }

    #[test]
    fn a_click_selects_that_session() {
        let mut app = agents_tab(with_agents(EACH_TOOL));
        let (x, y) = app.find("research").expect("the research row");
        app.click(x, y);
        assert_eq!(selected(&app), Some("gemini:d"));
        assert!(app.screen()[usize::from(y)].contains('▸'));
        assert!(app.text().contains("ReadFile decay.md"), "{}", app.text());
    }

    /// Each box border column of the top row: its column and its first and last rows.
    fn border_columns(buf: &Buffer) -> Vec<(u16, u16, u16)> {
        let top = 2;
        let symbol = |x: u16, y: u16| buf[(x, y)].symbol().to_string();
        (0..buf.area.width)
            .filter(|&x| matches!(symbol(x, top).as_str(), "╭" | "╮"))
            .map(|x| {
                let bottom = (top..buf.area.height)
                    .find(|&y| matches!(symbol(x, y).as_str(), "╰" | "╯"))
                    .expect("the box's bottom corner");
                (x, top, bottom)
            })
            .collect()
    }

    fn agents_80x24(state: State) -> Buffer {
        let mut state = state;
        state.tab = 2;
        App::open(state, 80, 24).buf
    }

    #[test]
    fn at_80_columns_servers_keep_their_stale_mark_beside_the_worktrees() {
        let state = super::fixtures::with_worktrees(with_agents(SIX), super::fixtures::FOUR);
        let screen = Screen::from_buffer(&agents_80x24(state)).text.join("\n");
        assert!(screen.contains("stale · agent ended"), "{screen}");
        assert!(screen.contains("⁴worktrees"), "{screen}");
    }

    #[test]
    fn wide_and_long_text_stays_inside_the_box() {
        let mut state = with_agents(SIX);
        let snapshot = state.agents.snapshot.as_mut().expect("a snapshot");
        let long = format!("cargo test {}", "x".repeat(289));
        let first = &mut snapshot.sessions[0];
        first.project = "プロジェクト名前長い".to_string();
        first.title = Some("長い".repeat(60));
        first.branch = Some("ブランチ".repeat(20));
        if let Some(doing) = first.doing.as_mut() {
            doing.arg = Some(long.clone());
        }
        if let Some(call) = first.timeline.last_mut() {
            call.arg = Some(long);
        }
        let wide = agents_80x24(state);
        let plain = agents_80x24(with_agents(SIX));
        let columns = border_columns(&plain);
        assert_eq!(
            columns.len(),
            4,
            "{}",
            Screen::from_buffer(&plain).text.join("\n")
        );
        for (x, top, bottom) in columns {
            for y in top..=bottom {
                assert_eq!(
                    wide[(x, y)].symbol(),
                    plain[(x, y)].symbol(),
                    "column {x} row {y}\n{}",
                    Screen::from_buffer(&wide).text.join("\n")
                );
            }
        }
    }
}
