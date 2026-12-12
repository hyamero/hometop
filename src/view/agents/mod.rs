//! The Agents tab: the running sessions and the selected one, plan limits, and token history.

mod history;
mod limits;

use ratatui::layout::Rect;

use crate::core::types::ToolId;
use crate::state::{State, agent_order, visible_tools};
use crate::view::ai::{ModelRow, model_rows};
use crate::view::boxes::{BoxSize, BoxViews, Rows, Surface};
use crate::view::frame::{BoxTitle, draw_box_frame, menu_button};
use crate::view::palette::{GREEN, Inks, tool_color};

const LIST_MIN_COLUMNS: i32 = 34;
const HISTORY_MIN_ROWS: i32 = 6;
/// History stops growing here, so spare rows go to the sessions above it.
const HISTORY_MAX_ROWS: i32 = 12;

/// The Agents tab's boxes for one frame of `state`.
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

    fn session_accent(&self) -> u32 {
        let selected = self.state.agents.selected.as_ref();
        agent_order(self.state)
            .into_iter()
            .find(|session| Some(&session.id) == selected)
            .map_or(GREEN, |session| tool_color(session.tool))
    }

    fn draw_sessions(&self, id: &str, rect: Rect, number: u32, out: &mut Surface) {
        let (accent, buttons) = match id {
            "agents" => (GREEN, vec![menu_button()]),
            _ => (self.session_accent(), Vec::new()),
        };
        let title = BoxTitle {
            number: Some(number),
            name: id,
            buttons,
            accent: Some(accent),
            ..BoxTitle::default()
        };
        draw_box_frame(out.buf, rect, &title, self.look, out.clicks);
    }
}

impl BoxViews for Agents<'_> {
    fn size(&self, id: &str, columns: i32) -> Option<BoxSize> {
        let size = match id {
            "agents" => BoxSize {
                min_rows: 4,
                min_columns: LIST_MIN_COLUMNS,
                rows: Rows::Grow,
                max_rows: None,
                weight: Some(1),
            },
            "session" => BoxSize {
                min_rows: 4,
                min_columns: 30,
                rows: Rows::Grow,
                max_rows: None,
                weight: Some(2),
            },
            "limits" => BoxSize {
                min_rows: limits::MIN_ROWS,
                min_columns: LIST_MIN_COLUMNS,
                rows: Rows::Fixed(limits::limits_rows(self.state, &self.tools, columns)),
                max_rows: None,
                weight: Some(1),
            },
            "history" => BoxSize {
                min_rows: HISTORY_MIN_ROWS,
                min_columns: 30,
                rows: Rows::Grow,
                max_rows: Some(HISTORY_MAX_ROWS),
                weight: Some(2),
            },
            _ => return None,
        };
        Some(size)
    }

    fn draw(&self, id: &str, rect: Rect, number: u32, out: &mut Surface) {
        let (state, look) = (self.state, self.look);
        match id {
            "agents" | "session" => self.draw_sessions(id, rect, number, out),
            "limits" => limits::draw_limits(out, rect, number, state, &self.tools, look),
            "history" => history::draw_history(out, rect, number, state, &self.models, look),
            _ => {}
        }
    }
}
