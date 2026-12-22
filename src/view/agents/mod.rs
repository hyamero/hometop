//! The Agents tab: the running sessions and the selected one, plan limits, and token history.

mod detail;
pub mod glance;
mod history;
mod limits;
mod list;
pub(crate) mod runs;
mod servers;
pub mod workspace;
mod worktrees;

use ratatui::layout::Rect;

use crate::core::types::ToolId;
use crate::state::{State, agent_order, server_order, visible_tools, worktree_order};
use crate::ui::draw::paint;
use crate::view::ai::{ModelRow, model_rows};
use crate::view::boxes::{BoxSize, BoxViews, Rows, Surface};
use crate::view::palette::{Inks, PANEL, RAISED, TEXT, ink};

/// Taller than this, the table scrolls rather than push the boxes under it off the screen.
const AGENTS_SCROLLS_PAST: i32 = 16;
const AGENTS_MIN_COLUMNS: i32 = 40;
/// Room for a plan's window, its meter, percent and reset.
const MIDDLE_MIN_COLUMNS: i32 = 24;
/// Room for a model name such as `claude-sonnet-5-5` beside its 30-day tokens and cost.
const HISTORY_MIN_COLUMNS: i32 = 37;
const HISTORY_MIN_ROWS: i32 = 6;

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
            "agents" => {
                let rows = list::agents_rows(agent_order(self.state).len());
                BoxSize {
                    min_rows: rows.min(AGENTS_SCROLLS_PAST),
                    min_columns: AGENTS_MIN_COLUMNS,
                    rows: Rows::Grow,
                    max_rows: None,
                    weight: None,
                }
            }
            "limits" => BoxSize {
                min_rows: limits::MIN_ROWS,
                min_columns: MIDDLE_MIN_COLUMNS,
                rows: Rows::Grow,
                max_rows: Some(limits::limits_rows(self.state, &self.tools, columns)),
                weight: None,
            },
            "servers" => BoxSize {
                min_rows: servers::MIN_ROWS,
                min_columns: MIDDLE_MIN_COLUMNS,
                rows: Rows::Fixed(servers::servers_rows(&server_order(self.state))),
                max_rows: Some(servers::MAX_ROWS),
                weight: None,
            },
            "worktrees" => BoxSize {
                min_rows: worktrees::MIN_ROWS,
                min_columns: MIDDLE_MIN_COLUMNS,
                rows: Rows::Fixed(worktrees::worktrees_rows(worktree_order(self.state).len())),
                max_rows: Some(worktrees::MAX_ROWS),
                weight: None,
            },
            "history" => BoxSize {
                min_rows: HISTORY_MIN_ROWS,
                min_columns: HISTORY_MIN_COLUMNS,
                rows: Rows::Grow,
                max_rows: Some(history::history_rows(self.models.len()).max(HISTORY_MIN_ROWS)),
                weight: None,
            },
            _ => return None,
        };
        Some(size)
    }

    fn draw(&self, id: &str, rect: Rect, number: u32, out: &mut Surface) {
        let (state, look) = (self.state, self.look);
        match id {
            "agents" => list::draw_list(out, rect, number, state, look),
            "servers" => servers::draw_servers(out, rect, number, state, look),
            "worktrees" => worktrees::draw_worktrees(out, rect, number, state, look),
            "limits" => limits::draw_limits(out, rect, number, state, &self.tools, look),
            "history" => history::draw_history(out, rect, number, state, &self.models, look),
            _ => {}
        }
    }
}

/// A table row's background and one-row clip; a selected row's band is painted out to the border.
fn row_band(out: &mut Surface, inner: Rect, y: i32, selected: bool) -> (u32, Rect) {
    if selected {
        let band = Rect::new(inner.x.saturating_sub(1), y as u16, inner.width + 2, 1);
        paint(out.buf, band, &ink(TEXT, RAISED, false, false));
    }
    let clip = Rect {
        y: y as u16,
        height: 1,
        ..inner
    };
    (if selected { RAISED } else { PANEL }, clip)
}

#[cfg(test)]
pub(crate) mod fixtures {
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
            title_gap: false,
        };
        let rect = out.buf.area;
        draw(&mut out, rect);
        buf
    }

    pub fn lines(buf: &Buffer) -> Vec<String> {
        Screen::from_buffer(buf).text
    }

    /// The foreground of the cell `needle` starts at.
    pub fn fg(buf: &Buffer, needle: &str) -> Option<u32> {
        let (x, y) =
            find(buf, needle).unwrap_or_else(|| panic!("{needle}\n{}", lines(buf).join("\n")));
        crate::ui::draw::rgb_of(buf[(x, y)].fg)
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
    use crate::view::palette::{AMBER, PANEL, RAISED};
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
        let (x, y) = app.find("zsh startup profiling").expect("the dotfiles row");
        assert_eq!(app.bg(x, y), Some(PANEL));
        app.press("j");
        assert_eq!(app.bg(x, y), Some(RAISED));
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
        assert_eq!(app.bg(x, y), Some(RAISED));
        assert!(
            app.text().contains("session     ~/notes/research"),
            "{}",
            app.text()
        );
    }

    /// Each box's side borders: their column and the box's first and last rows.
    fn border_columns(buf: &Buffer) -> Vec<(u16, u16, u16)> {
        let symbol = |x: u16, y: u16| buf[(x, y)].symbol().to_string();
        let tops = (0..buf.area.height)
            .flat_map(|y| (0..buf.area.width).map(move |x| (x, y)))
            .filter(|&(x, y)| matches!(symbol(x, y).as_str(), "╭" | "╮"));
        tops.map(|(x, top)| {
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
    fn at_80_columns_the_middle_row_keeps_all_three_boxes() {
        let state = super::fixtures::with_worktrees(with_agents(SIX), super::fixtures::FOUR);
        let screen = Screen::from_buffer(&agents_80x24(state)).text.join("\n");
        for title in ["²limits", "³servers", "⁴worktrees"] {
            assert!(screen.contains(title), "{title}\n{screen}");
        }
        assert!(screen.contains("⁵history⋯"), "{screen}");
    }

    #[test]
    fn on_a_tall_screen_history_fits_its_models_and_the_agents_box_takes_the_rest() {
        let mut state = with_agents(SIX);
        state.tab = 2;
        let buf = App::open(state, 200, 70).buf;
        let mut left: Vec<(u16, u16)> = border_columns(&buf)
            .into_iter()
            .filter(|&(x, _, _)| x == 1)
            .map(|(_, top, bottom)| (top, bottom))
            .collect();
        left.sort_unstable();
        let height = |(top, bottom): (u16, u16)| i32::from(bottom - top + 1);
        let screen = Screen::from_buffer(&buf).text.join("\n");
        let three_models_and_their_heads = 2 + 1 + 1 + 3;
        assert_eq!(
            height(*left.last().expect("the history box")),
            three_models_and_their_heads,
            "{screen}"
        );
        assert!(
            height(left[0]) > super::list::agents_rows(6) + 1,
            "the agents box keeps only its rows\n{screen}"
        );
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
            8,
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
