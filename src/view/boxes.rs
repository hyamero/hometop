//! Where a tab's boxes go: rows of boxes sharing the width by weight, boxes dropped
//! in the tab's order when the screen can't hold them, and leftover rows for a filler.

use std::collections::HashSet;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::ui::layout::{Dir, split};
use crate::view::clicks::Clicks;
use crate::view::hover::Hover;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rows {
    Fixed(i32),
    Grow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoxSize {
    pub min_rows: i32,
    pub min_columns: i32,
    pub rows: Rows,
    /// How tall a growing box may get; `None` is no limit.
    pub max_rows: Option<i32>,
    /// The box's share of its row's width; `None` is 1.
    pub weight: Option<i32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed<'a> {
    pub id: &'a str,
    pub rect: Rect,
}

/// Leftover rows to fill, above the row holding `before` or at the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Filler<'a> {
    pub before: Option<&'a str>,
    pub min_rows: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout<'a> {
    pub placed: Vec<Placed<'a>>,
    pub dropped: Vec<&'a str>,
    pub filler: Option<Rect>,
}

/// What a box draws into: the screen, and the frame's click targets and tip.
pub struct Surface<'a> {
    pub buf: &'a mut Buffer,
    pub clicks: &'a mut Clicks,
    pub hover: &'a mut Hover,
    /// A box showed the greeting and clock, so the header leaves them out.
    pub greeted: bool,
    /// The scroll offset the process list settled on while drawing.
    pub proc_offset: Option<usize>,
}

/// A tab's boxes (`BoxView`): how big each wants to be, and how it draws once placed.
pub trait BoxViews {
    /// `None` for an id the tab has no view for.
    fn size(&self, id: &str, columns: i32) -> Option<BoxSize>;
    fn draw(&self, id: &str, rect: Rect, number: u32, out: &mut Surface);
}

/// The columns between two boxes in a row.
pub const GAP: u16 = 1;

const UNLIMITED: i32 = i32::MAX;

struct Planned<'a> {
    id: &'a str,
    x: u16,
    columns: u16,
}

struct RowPlan<'a> {
    boxes: Vec<Planned<'a>>,
    min_rows: i32,
    max_rows: i32,
    start_rows: i32,
    grows: bool,
}

fn row_widths<'a>(
    area: Rect,
    row: &[&'a str],
    sizer: &impl Fn(&str, i32) -> BoxSize,
) -> Vec<Planned<'a>> {
    let columns = i32::from(area.width);
    let weights: Vec<i32> = row
        .iter()
        .map(|id| -sizer(id, columns).weight.unwrap_or(1))
        .collect();
    split(Rect { height: 1, ..area }, Dir::Columns, &weights, GAP)
        .into_iter()
        .zip(row)
        .map(|(rect, id)| Planned {
            id,
            x: rect.x,
            columns: rect.width,
        })
        .collect()
}

fn plan_row<'a>(area: Rect, row: &[&'a str], sizer: &impl Fn(&str, i32) -> BoxSize) -> RowPlan<'a> {
    let boxes = row_widths(area, row, sizer);
    let sizes: Vec<BoxSize> = boxes
        .iter()
        .map(|planned| sizer(planned.id, i32::from(planned.columns)))
        .collect();
    let min_rows = sizes
        .iter()
        .map(|size| size.min_rows)
        .max()
        .unwrap_or(i32::MIN);
    let grows = sizes.iter().any(|size| size.rows == Rows::Grow);
    let fixed = sizes
        .iter()
        .map(|size| match size.rows {
            Rows::Fixed(rows) => rows,
            Rows::Grow => 0,
        })
        .fold(min_rows, i32::max);
    let tallest = sizes
        .iter()
        .map(|size| match size.rows {
            Rows::Fixed(rows) => rows,
            Rows::Grow => size.max_rows.unwrap_or(UNLIMITED),
        })
        .max()
        .unwrap_or(i32::MIN);
    RowPlan {
        boxes,
        min_rows,
        max_rows: fixed.max(tallest),
        start_rows: fixed,
        grows,
    }
}

fn too_narrow(area: Rect, row: &[&str], sizer: &impl Fn(&str, i32) -> BoxSize) -> bool {
    let columns = i32::from(area.width);
    let gaps = i32::from(GAP) * (row.len() as i32 - 1);
    let needed: i32 = row
        .iter()
        .map(|id| sizer(id, columns).min_columns)
        .sum::<i32>()
        + gaps;
    needed > columns
}

fn heights_for(plans: &[RowPlan], available: i32) -> Vec<i32> {
    let mut heights: Vec<i32> = plans.iter().map(|plan| plan.start_rows).collect();
    let mut spare = available - heights.iter().sum::<i32>();
    for (index, plan) in plans.iter().enumerate().rev() {
        if spare >= 0 {
            break;
        }
        let give = (-spare).min(heights[index] - plan.min_rows);
        heights[index] -= give;
        spare += give;
    }
    if spare <= 0 {
        return heights;
    }
    let below_max = |heights: &[i32], index: &usize| heights[*index] < plans[*index].max_rows;
    let mut open: Vec<usize> = (0..plans.len())
        .filter(|&index| plans[index].grows)
        .filter(|index| below_max(&heights, index))
        .collect();
    while spare > 0 && !open.is_empty() {
        let share = (spare / open.len() as i32).max(1);
        for &index in &open {
            let room = plans[index].max_rows - heights[index];
            let give = share.min(room).min(spare);
            heights[index] += give;
            spare -= give;
        }
        open.retain(|index| below_max(&heights, index));
    }
    heights
}

pub fn layout_boxes<'a>(
    area: Rect,
    rows: &[&[&'a str]],
    drop: &[&'a str],
    hidden: &HashSet<&str>,
    sizer: impl Fn(&str, i32) -> BoxSize,
    filler: Option<Filler<'a>>,
) -> Layout<'a> {
    let mut dropped: Vec<&'a str> = Vec::new();
    let visible_rows = |dropped: &[&str]| -> Vec<Vec<&'a str>> {
        rows.iter()
            .map(|row| {
                let shown = row
                    .iter()
                    .filter(|id| !hidden.contains(*id) && !dropped.contains(id));
                shown.copied().collect::<Vec<_>>()
            })
            .filter(|row| !row.is_empty())
            .collect()
    };
    let next_drop = |among: &[&str], dropped: &[&str]| {
        drop.iter()
            .copied()
            .find(|id| among.contains(id) && !dropped.contains(id))
    };
    loop {
        let current = visible_rows(&dropped);
        let candidate = match current.iter().find(|row| too_narrow(area, row, &sizer)) {
            Some(narrow) => next_drop(narrow, &dropped),
            None => {
                let min_total: i32 = current
                    .iter()
                    .map(|row| plan_row(area, row, &sizer).min_rows)
                    .sum();
                if min_total > i32::from(area.height) {
                    next_drop(&current.concat(), &dropped)
                } else {
                    None
                }
            }
        };
        let Some(candidate) = candidate else {
            break;
        };
        dropped.push(candidate);
    }
    let shown = visible_rows(&dropped);
    let plans: Vec<RowPlan> = shown
        .iter()
        .map(|row| plan_row(area, row, &sizer))
        .collect();
    let heights = heights_for(&plans, i32::from(area.height));
    let spare = i32::from(area.height) - heights.iter().sum::<i32>();
    let filler_rows = match filler {
        Some(filler) if spare >= filler.min_rows => spare,
        _ => 0,
    };
    let before_row = filler
        .and_then(|filler| filler.before)
        .and_then(|before| shown.iter().position(|row| row.contains(&before)));
    let filler_at = before_row.unwrap_or(plans.len());
    let mut layout = Layout {
        placed: Vec::new(),
        dropped,
        filler: None,
    };
    let bottom = i32::from(area.y) + i32::from(area.height);
    let mut y = i32::from(area.y);
    let place_filler = |y: &mut i32, layout: &mut Layout| {
        if filler_rows == 0 {
            return;
        }
        layout.filler = Some(Rect::new(area.x, *y as u16, area.width, filler_rows as u16));
        *y += filler_rows;
    };
    for (index, plan) in plans.iter().enumerate() {
        if index == filler_at {
            place_filler(&mut y, &mut layout);
        }
        let height = heights[index].min(bottom - y);
        if height <= 0 {
            continue;
        }
        for planned in &plan.boxes {
            let rect = Rect::new(planned.x, y as u16, planned.columns, height as u16);
            layout.placed.push(Placed {
                id: planned.id,
                rect,
            });
        }
        y += height;
    }
    if filler_at == plans.len() {
        place_filler(&mut y, &mut layout);
    }
    layout
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tabs::TABS;

    const AREA: Rect = Rect::new(0, 0, 100, 30);

    const fn fixed(min_rows: i32, min_columns: i32, rows: i32) -> BoxSize {
        BoxSize {
            min_rows,
            min_columns,
            rows: Rows::Fixed(rows),
            max_rows: None,
            weight: None,
        }
    }

    const fn grow(min_rows: i32, min_columns: i32, weight: i32) -> BoxSize {
        BoxSize {
            min_rows,
            min_columns,
            rows: Rows::Grow,
            max_rows: None,
            weight: Some(weight),
        }
    }

    fn overview_size(id: &str) -> BoxSize {
        match id {
            "mac" => fixed(5, 30, 7),
            "agents" => grow(4, 30, 3),
            "tokens" => grow(6, 20, 2),
            "github" => fixed(9, 30, 9),
            other => panic!("no box {other}"),
        }
    }

    fn overview(area: Rect, hidden: &[&str], size: impl Fn(&str) -> BoxSize) -> Layout<'static> {
        let spec = &TABS[0];
        let hidden = hidden.iter().copied().collect();
        layout_boxes(area, spec.rows, spec.drop, &hidden, |id, _| size(id), None)
    }

    fn rect_of(layout: &Layout, id: &str) -> Option<Rect> {
        layout
            .placed
            .iter()
            .find(|placed| placed.id == id)
            .map(|placed| placed.rect)
    }

    #[test]
    fn a_hidden_box_gives_its_width_to_the_box_beside_it() {
        let layout = overview(AREA, &["tokens"], overview_size);
        assert_eq!(rect_of(&layout, "tokens"), None);
        assert_eq!(rect_of(&layout, "agents").map(|rect| rect.width), Some(100));
        assert!(layout.dropped.is_empty());
    }

    #[test]
    fn visible_boxes_share_a_row_by_weight_with_a_one_column_gap() {
        let layout = overview(AREA, &[], overview_size);
        let agents = rect_of(&layout, "agents").expect("agents");
        let tokens = rect_of(&layout, "tokens").expect("tokens");
        assert_eq!(agents.width, 59);
        assert_eq!((tokens.x, tokens.width), (60, 40));
    }

    #[test]
    fn hiding_a_whole_row_hands_its_height_to_the_growing_row() {
        let size = |id: &str| match id {
            "cpu" => fixed(5, 20, 8),
            "mem" | "net" => fixed(6, 20, 9),
            "disks" => grow(4, 20, 2),
            "proc" => grow(6, 20, 3),
            other => panic!("no box {other}"),
        };
        let spec = &TABS[1];
        let system = |hidden: &[&'static str]| {
            let hidden = hidden.iter().copied().collect();
            layout_boxes(AREA, spec.rows, spec.drop, &hidden, |id, _| size(id), None)
        };
        let all = system(&[]);
        let hidden = system(&["mem", "net"]);
        assert_eq!(rect_of(&all, "proc").map(|rect| rect.height), Some(13));
        let proc = rect_of(&hidden, "proc").expect("proc");
        assert_eq!((proc.y, proc.height), (8, 22));
    }

    #[test]
    fn boxes_that_dont_fit_step_aside_in_the_tabs_drop_order() {
        let small = Rect { height: 22, ..AREA };
        let layout = overview(small, &[], |id| match id {
            "agents" => grow(10, 30, 3),
            other => overview_size(other),
        });
        assert_eq!(layout.dropped, ["github"]);
        assert_eq!(rect_of(&layout, "github"), None);
        let used = layout
            .placed
            .iter()
            .map(|placed| placed.rect.bottom())
            .max();
        assert_eq!(used, Some(22));
    }

    #[test]
    fn the_first_box_always_renders_clamped_to_the_area() {
        let tiny = Rect { height: 3, ..AREA };
        let layout = overview(tiny, &[], overview_size);
        assert_eq!(layout.dropped, ["github", "tokens", "agents"]);
        assert_eq!(rect_of(&layout, "mac"), Some(Rect::new(0, 0, 100, 3)));
    }

    #[test]
    fn a_box_too_narrow_for_its_row_steps_aside() {
        let narrow = Rect { width: 45, ..AREA };
        let layout = overview(narrow, &[], overview_size);
        assert_eq!(layout.dropped, ["tokens"]);
        assert_eq!(rect_of(&layout, "agents").map(|rect| rect.width), Some(45));
    }

    #[test]
    fn growing_boxes_stop_at_their_max_rows_and_the_rows_left_over_stay_empty() {
        let size = |id: &str| match id {
            "mac" => BoxSize {
                max_rows: Some(9),
                weight: None,
                ..grow(5, 30, 1)
            },
            "agents" => BoxSize {
                weight: Some(3),
                ..fixed(4, 30, 6)
            },
            "tokens" => BoxSize {
                max_rows: Some(14),
                ..grow(6, 20, 2)
            },
            "github" => fixed(9, 30, 9),
            other => panic!("no box {other}"),
        };
        let layout = overview(Rect { height: 40, ..AREA }, &[], size);
        assert_eq!(rect_of(&layout, "mac").map(|rect| rect.height), Some(9));
        assert_eq!(rect_of(&layout, "tokens").map(|rect| rect.height), Some(14));
        let github = rect_of(&layout, "github").expect("github");
        assert_eq!((github.y, github.height), (9 + 14, 9));
    }

    const TALL: Rect = Rect::new(0, 0, 40, 20);
    const PAIR: [&[&str]; 2] = [&["a"], &["b"]];

    fn pair(area: Rect, hidden: &[&str]) -> Layout<'static> {
        let size = |id: &str, _| match id {
            "a" => fixed(5, 10, 5),
            _ => fixed(3, 10, 3),
        };
        let hidden = hidden.iter().copied().collect();
        let filler = Filler {
            before: Some("b"),
            min_rows: 5,
        };
        layout_boxes(area, &PAIR, &[], &hidden, size, Some(filler))
    }

    #[test]
    fn leftover_rows_become_a_filler_above_the_named_box() {
        let layout = pair(TALL, &[]);
        assert_eq!(layout.filler, Some(Rect::new(0, 5, 40, 12)));
        assert_eq!(rect_of(&layout, "b").map(|rect| rect.y), Some(17));
    }

    #[test]
    fn too_few_leftover_rows_leave_no_filler() {
        let layout = pair(Rect { height: 12, ..TALL }, &[]);
        assert_eq!(layout.filler, None);
        assert_eq!(rect_of(&layout, "b").map(|rect| rect.y), Some(5));
    }

    #[test]
    fn a_filler_before_a_hidden_box_goes_to_the_end() {
        let layout = pair(TALL, &["b"]);
        assert_eq!(layout.filler, Some(Rect::new(0, 5, 40, 15)));
    }
}
