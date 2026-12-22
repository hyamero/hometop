//! Where a tab's boxes go: rows of boxes sharing the width by weight, boxes dropped
//! in the tab's order when the screen can't hold them.

use std::collections::HashSet;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::tabs::TabSpec;
use crate::ui::layout::{Dir, split};
use crate::view::clicks::Clicks;
use crate::view::frame::{BoxInner, BoxTitle, box_inner, draw_box_frame};
use crate::view::hover::Hover;
use crate::view::palette::Inks;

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
    /// How tall a growing box may get; `None` is no limit. A fixed box with a max above its
    /// rows grows toward it when the screen has rows to spare.
    pub max_rows: Option<i32>,
    /// The box's share of its row's width; `None` is 1.
    pub weight: Option<i32>,
}

impl BoxSize {
    /// The size with a row for a blank line under the title.
    fn with_title_gap(self) -> BoxSize {
        BoxSize {
            rows: match self.rows {
                Rows::Fixed(rows) => Rows::Fixed(rows + 1),
                Rows::Grow => Rows::Grow,
            },
            max_rows: self.max_rows.map(|rows| rows + 1),
            ..self
        }
    }

    /// The most rows it takes, or `UNLIMITED`.
    fn tallest(self) -> i32 {
        match self.rows {
            Rows::Fixed(rows) => self.max_rows.map_or(rows, |max| max.max(rows)),
            Rows::Grow => self.max_rows.unwrap_or(UNLIMITED),
        }
    }

    /// The rows it must still get beside a blank title row, having got `had` without one: a fixed
    /// box its rows, a growing box with a most the rows it had, and one without its least.
    fn keeps(self, had: i32) -> i32 {
        match (self.rows, self.max_rows) {
            (Rows::Fixed(rows), _) => rows.max(self.min_rows),
            (Rows::Grow, Some(max)) => had.min(max),
            (Rows::Grow, None) => self.min_rows,
        }
    }

    fn grows(self) -> bool {
        match self.rows {
            Rows::Fixed(rows) => self.max_rows.is_some_and(|max| max > rows),
            Rows::Grow => true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed<'a> {
    pub id: &'a str,
    pub rect: Rect,
    /// The box on its left it shares a wall with.
    pub joins: Option<&'a str>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout<'a> {
    pub placed: Vec<Placed<'a>>,
    pub dropped: Vec<&'a str>,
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
    /// Where a box left room for the wallpaper.
    pub window: Option<Rect>,
    /// The box being drawn leaves a blank row under its title.
    pub title_gap: bool,
}

impl Surface<'_> {
    /// Draws a box's border and title, and gives the rect it holds.
    pub fn frame(&mut self, rect: Rect, title: &BoxTitle, look: &Inks) -> BoxInner {
        let inner = draw_box_frame(self.buf, rect, title, look, self.clicks);
        BoxInner {
            rect: self.below_gap(inner.rect),
            ..inner
        }
    }

    /// The rect `frame` gives for a box at `rect`.
    pub fn inner(&self, rect: Rect) -> Rect {
        self.below_gap(box_inner(rect))
    }

    fn below_gap(&self, inner: Rect) -> Rect {
        if self.title_gap && inner.height >= 2 {
            Rect {
                y: inner.y + 1,
                height: inner.height - 1,
                ..inner
            }
        } else {
            inner
        }
    }
}

/// A tab's boxes (`BoxView`): how big each wants to be, and how it draws once placed.
pub trait BoxViews {
    /// `None` for an id the tab has no view for.
    fn size(&self, id: &str, columns: i32) -> Option<BoxSize>;
    fn draw(&self, id: &str, rect: Rect, number: u32, out: &mut Surface);
    /// The colour a box tints its border with, if it has one.
    fn accent(&self, _id: &str) -> Option<u32> {
        None
    }

    /// Whether a box leaves a blank row under its title when the tab has the rows for it.
    fn title_gap(&self, _id: &str) -> bool {
        true
    }

    /// Told the boxes a first layout had no room for, so the rest can size to the screen they
    /// actually share.
    fn size_without(&mut self, _dropped: &[&'static str]) {}

    /// The boxes to give up so a box `layout` cropped can show whole.
    fn uncrop(&self, _layout: &Layout) -> &'static [&'static str] {
        &[]
    }
}

/// The columns between two boxes in a row.
pub const GAP: u16 = 1;

const UNLIMITED: i32 = i32::MAX;

struct Planned<'a> {
    id: &'a str,
    x: u16,
    columns: u16,
    joins: Option<&'a str>,
}

struct RowPlan<'a> {
    boxes: Vec<Planned<'a>>,
    min_rows: i32,
    max_rows: i32,
    start_rows: i32,
    grows: bool,
    /// Gives way before the other rows when the screen is short.
    yields: bool,
}

type Row = Vec<&'static str>;

/// The rows stacked down the area, or a box running down beside the rows below the `top` ones.
enum Shape {
    Stacked(Vec<Row>),
    Beside {
        top: Vec<Row>,
        left: Vec<Row>,
        side: &'static str,
        left_area: Rect,
        side_area: Rect,
    },
}

fn is_joined(spec: &TabSpec, left: &str, right: &str) -> bool {
    spec.joined.contains(&(left, right))
}

fn joins_in(spec: &TabSpec, row: &[&str]) -> i32 {
    row.windows(2)
        .filter(|pair| is_joined(spec, pair[0], pair[1]))
        .count() as i32
}

fn row_widths(
    area: Rect,
    row: &[&'static str],
    spec: &TabSpec,
    sizer: &impl Fn(&str, i32) -> BoxSize,
) -> Vec<Planned<'static>> {
    let columns = i32::from(area.width);
    let weights: Vec<i32> = row
        .iter()
        .map(|id| -sizer(id, columns).weight.unwrap_or(1))
        .collect();
    let mut planned: Vec<Planned> = split(Rect { height: 1, ..area }, Dir::Columns, &weights, GAP)
        .into_iter()
        .zip(row)
        .map(|(rect, id)| Planned {
            id,
            x: rect.x,
            columns: rect.width,
            joins: None,
        })
        .collect();
    for index in 1..planned.len() {
        let left = planned[index - 1].id;
        if planned[index].columns > 0 && is_joined(spec, left, planned[index].id) {
            planned[index - 1].columns += GAP + 1;
            planned[index].joins = Some(left);
        }
    }
    planned
}

fn plan_row(
    area: Rect,
    row: &[&'static str],
    spec: &TabSpec,
    sizer: &impl Fn(&str, i32) -> BoxSize,
) -> RowPlan<'static> {
    let boxes = row_widths(area, row, spec, sizer);
    let sizes: Vec<BoxSize> = boxes
        .iter()
        .map(|planned| sizer(planned.id, i32::from(planned.columns)))
        .collect();
    let min_rows = sizes
        .iter()
        .map(|size| size.min_rows)
        .max()
        .unwrap_or(i32::MIN);
    let grows = sizes.iter().any(|size| size.grows());
    let fixed = sizes
        .iter()
        .map(|size| match size.rows {
            Rows::Fixed(rows) => rows,
            Rows::Grow => 0,
        })
        .fold(min_rows, i32::max);
    let tallest = sizes
        .iter()
        .map(|size| size.tallest())
        .max()
        .unwrap_or(i32::MIN);
    let yields = row.iter().any(|id| spec.yields.contains(id));
    RowPlan {
        boxes,
        min_rows,
        max_rows: fixed.max(tallest),
        start_rows: fixed,
        grows,
        yields,
    }
}

fn too_narrow(
    area: Rect,
    row: &[&str],
    spec: &TabSpec,
    sizer: &impl Fn(&str, i32) -> BoxSize,
) -> bool {
    let columns = i32::from(area.width);
    let gaps = i32::from(GAP) * (row.len() as i32 - 1) - i32::from(GAP + 1) * joins_in(spec, row);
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
    let yielding_first = (0..plans.len())
        .rev()
        .filter(|&index| plans[index].yields)
        .chain((0..plans.len()).rev().filter(|&index| !plans[index].yields));
    for index in yielding_first {
        if spare >= 0 {
            break;
        }
        let give = (-spare).min(heights[index] - plans[index].min_rows);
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

fn visible_rows(spec: &TabSpec, hidden: &HashSet<&str>, dropped: &[&str]) -> Vec<Row> {
    spec.rows
        .iter()
        .map(|row| {
            row.iter()
                .copied()
                .filter(|id| !hidden.contains(id) && !dropped.contains(id))
                .collect::<Row>()
        })
        .filter(|row| !row.is_empty())
        .collect()
}

fn shape_of(
    area: Rect,
    spec: &TabSpec,
    rows: Vec<Row>,
    sizer: &impl Fn(&str, i32) -> BoxSize,
) -> Shape {
    let Some((at, side)) = spec.span.and_then(|side| {
        let at = rows.iter().position(|row| row.contains(&side))?;
        Some((at, side))
    }) else {
        return Shape::Stacked(rows);
    };
    let own: Row = rows[at].iter().copied().filter(|id| *id != side).collect();
    let left: Vec<Row> = std::iter::once(own)
        .chain(rows[at + 1..].iter().cloned())
        .filter(|row| !row.is_empty())
        .collect();
    if left.is_empty() {
        return Shape::Stacked(rows);
    }
    let weight = sizer(side, i32::from(area.width)).weight.unwrap_or(1);
    let halves = split(
        Rect { height: 1, ..area },
        Dir::Columns,
        &[-1, -weight],
        GAP,
    );
    let column = |half: Rect| Rect {
        x: half.x,
        width: half.width,
        ..area
    };
    let (left_area, side_area) = (column(halves[0]), column(halves[1]));
    let fits = left
        .iter()
        .all(|row| !too_narrow(left_area, row, spec, sizer))
        && sizer(side, i32::from(side_area.width)).min_columns <= i32::from(side_area.width);
    if fits {
        Shape::Beside {
            top: rows[..at].to_vec(),
            left,
            side,
            left_area,
            side_area,
        }
    } else {
        let mut stacked = rows[..at].to_vec();
        stacked.extend(left);
        stacked.push(vec![side]);
        Shape::Stacked(stacked)
    }
}

/// The plan for the side box and the rows beside it, as one row of the column they stand in.
fn beside_plan(left: &[RowPlan], side: BoxSize) -> RowPlan<'static> {
    let side_start = match side.rows {
        Rows::Fixed(rows) => rows.max(side.min_rows),
        Rows::Grow => side.min_rows,
    };
    let side_max = side.tallest();
    let sum = |rows: fn(&RowPlan) -> i32| left.iter().map(rows).fold(0, i32::saturating_add);
    RowPlan {
        boxes: Vec::new(),
        min_rows: sum(|plan| plan.min_rows).max(side.min_rows),
        max_rows: sum(|plan| plan.max_rows).max(side_max),
        start_rows: sum(|plan| plan.start_rows).max(side_start),
        grows: side.grows() || left.iter().any(|plan| plan.grows),
        yields: false,
    }
}

/// The next box to drop when the shape doesn't fit, or `None` when it does or nothing can go.
fn overflow(
    area: Rect,
    spec: &TabSpec,
    shape: &Shape,
    dropped: &[&str],
    sizer: &impl Fn(&str, i32) -> BoxSize,
) -> Option<&'static str> {
    let next_drop = |among: &[&str]| {
        spec.drop
            .iter()
            .copied()
            .find(|id| among.contains(id) && !dropped.contains(id))
    };
    let (top, all): (&[Row], Row) = match shape {
        Shape::Stacked(rows) => (rows, rows.concat()),
        Shape::Beside {
            top, left, side, ..
        } => {
            let mut all = top.concat();
            all.extend(left.concat());
            all.push(side);
            (top, all)
        }
    };
    if let Some(narrow) = top.iter().find(|row| too_narrow(area, row, spec, sizer)) {
        return next_drop(narrow);
    }
    let min_rows = |area: Rect, rows: &[Row]| -> i32 {
        rows.iter()
            .map(|row| plan_row(area, row, spec, sizer).min_rows)
            .sum()
    };
    let needed = match shape {
        Shape::Stacked(rows) => min_rows(area, rows),
        Shape::Beside {
            top,
            left,
            side,
            left_area,
            side_area,
        } => {
            let side_rows = sizer(side, i32::from(side_area.width)).min_rows;
            min_rows(area, top) + min_rows(*left_area, left).max(side_rows)
        }
    };
    (needed > i32::from(area.height))
        .then(|| next_drop(&all))
        .flatten()
}

fn place_rows(
    layout: &mut Layout<'static>,
    plans: &[RowPlan<'static>],
    heights: &[i32],
    y: &mut i32,
    bottom: i32,
) {
    for (plan, &wanted) in plans.iter().zip(heights) {
        let height = wanted.min(bottom - *y);
        if height <= 0 {
            continue;
        }
        for planned in &plan.boxes {
            layout.placed.push(Placed {
                id: planned.id,
                rect: Rect::new(planned.x, *y as u16, planned.columns, height as u16),
                joins: planned.joins,
            });
        }
        *y += height;
    }
}

pub fn layout_boxes(
    area: Rect,
    spec: &TabSpec,
    hidden: &HashSet<&str>,
    sizer: impl Fn(&str, i32) -> BoxSize,
) -> Layout<'static> {
    let mut dropped: Vec<&'static str> = Vec::new();
    let shape = loop {
        let shape = shape_of(area, spec, visible_rows(spec, hidden, &dropped), &sizer);
        match overflow(area, spec, &shape, &dropped, &sizer) {
            Some(candidate) => dropped.push(candidate),
            None => break shape,
        }
    };
    let mut layout = Layout {
        placed: Vec::new(),
        dropped,
    };
    let bottom = i32::from(area.y) + i32::from(area.height);
    let mut y = i32::from(area.y);
    let plan_all = |area: Rect, rows: &[Row]| -> Vec<RowPlan<'static>> {
        rows.iter()
            .map(|row| plan_row(area, row, spec, &sizer))
            .collect()
    };
    match shape {
        Shape::Stacked(rows) => {
            let plans = plan_all(area, &rows);
            let heights = heights_for(&plans, i32::from(area.height));
            place_rows(&mut layout, &plans, &heights, &mut y, bottom);
        }
        Shape::Beside {
            top,
            left,
            side,
            left_area,
            side_area,
        } => {
            let mut plans = plan_all(area, &top);
            let left_plans = plan_all(left_area, &left);
            plans.push(beside_plan(
                &left_plans,
                sizer(side, i32::from(side_area.width)),
            ));
            let heights = heights_for(&plans, i32::from(area.height));
            let (beside_height, top_heights) = heights
                .split_last()
                .map_or((0, &[][..]), |(last, rest)| (*last, rest));
            place_rows(
                &mut layout,
                &plans[..top.len()],
                top_heights,
                &mut y,
                bottom,
            );
            let height = beside_height.min(bottom - y);
            if height > 0 {
                let mut left_y = y;
                let left_heights = heights_for(&left_plans, height);
                place_rows(
                    &mut layout,
                    &left_plans,
                    &left_heights,
                    &mut left_y,
                    y + height,
                );
                layout.placed.push(Placed {
                    id: side,
                    rect: Rect::new(side_area.x, y as u16, side_area.width, height as u16),
                    joins: None,
                });
            }
        }
    }
    layout
}

/// Lays the tab out with a blank row under the title of each box `gapped` names when no box
/// loses content to it (see `BoxSize::keeps`), and without them otherwise. Gives the layout
/// and whether it has the blank rows.
pub fn layout_with_title_gaps(
    area: Rect,
    spec: &TabSpec,
    hidden: &HashSet<&str>,
    sizer: impl Fn(&str, i32) -> BoxSize,
    gapped: impl Fn(&str) -> bool,
) -> (Layout<'static>, bool) {
    let roomy = layout_boxes(area, spec, hidden, |id, columns| {
        let size = sizer(id, columns);
        if gapped(id) {
            size.with_title_gap()
        } else {
            size
        }
    });
    let tight = layout_boxes(area, spec, hidden, &sizer);
    let fits = roomy.dropped.len() <= tight.dropped.len()
        && roomy.placed.iter().all(|placed| {
            let size = sizer(placed.id, i32::from(placed.rect.width));
            let rows = i32::from(placed.rect.height) - i32::from(gapped(placed.id));
            let tight_rows = tight
                .placed
                .iter()
                .find(|other| other.id == placed.id)
                .map_or(0, |other| i32::from(other.rect.height));
            rows >= size.keeps(tight_rows)
        });
    if fits { (roomy, true) } else { (tight, false) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tabs::TABS;
    use proptest::prelude::*;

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

    /// The Overview's rows without its process and servers row, which the cases here leave out.
    fn overview(area: Rect, hidden: &[&str], size: impl Fn(&str) -> BoxSize) -> Layout<'static> {
        let hidden = hidden.iter().copied().chain(["proc", "servers"]).collect();
        layout_boxes(area, &TABS[0], &hidden, |id, _| size(id))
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

    fn system_size(id: &str) -> BoxSize {
        match id {
            "cpu" => fixed(5, 40, 8),
            "gpu" => fixed(5, 30, 8),
            "mem" => fixed(6, 20, 9),
            "disks" => fixed(6, 20, 9),
            "net" => grow(6, 30, 1),
            "proc" => grow(6, 30, 1),
            other => panic!("no box {other}"),
        }
    }

    fn system(area: Rect, hidden: &[&'static str]) -> Layout<'static> {
        let hidden = hidden.iter().copied().collect();
        layout_boxes(area, &TABS[1], &hidden, |id, _| system_size(id))
    }

    #[test]
    fn the_spanning_box_runs_down_beside_the_rows_below_its_own() {
        let layout = system(AREA, &[]);
        let proc = rect_of(&layout, "proc").expect("proc");
        let net = rect_of(&layout, "net").expect("net");
        let mem = rect_of(&layout, "mem").expect("mem");
        assert_eq!((proc.y, proc.height), (8, 22));
        assert_eq!((mem.y, mem.height), (8, 9));
        assert_eq!((net.y, net.height), (17, 13));
        assert_eq!(net.x, 0);
        assert_eq!(proc.x, net.right() + GAP);
        assert_eq!(proc.right(), 100);
    }

    #[test]
    fn joined_boxes_share_one_wall_and_the_right_one_knows_it() {
        let layout = system(AREA, &[]);
        let mem = rect_of(&layout, "mem").expect("mem");
        let disks = rect_of(&layout, "disks").expect("disks");
        assert_eq!(disks.x, mem.right() - 1);
        assert_eq!(disks.right(), rect_of(&layout, "net").expect("net").right());
        let joins = |id: &str| {
            layout
                .placed
                .iter()
                .find(|placed| placed.id == id)
                .and_then(|placed| placed.joins)
        };
        assert_eq!(joins("disks"), Some("mem"));
        assert_eq!(joins("mem"), None);
        let alone = system(AREA, &["mem"]);
        let disks = rect_of(&alone, "disks").expect("disks");
        assert_eq!(disks.x, 0);
        assert!(alone.placed.iter().all(|placed| placed.joins.is_none()));
    }

    #[test]
    fn a_joined_box_with_no_columns_leaves_its_neighbour_inside_the_area() {
        let empty = fixed(0, 0, 1);
        let none = Rect::new(0, 0, 0, 9);
        let layout = layout_boxes(none, &TABS[1], &HashSet::new(), |_, _| empty);
        for placed in &layout.placed {
            assert_eq!(placed.rect.width, 0, "{}", placed.id);
        }
    }

    #[test]
    fn hiding_the_rows_beside_the_spanning_box_hands_it_the_whole_width() {
        let layout = system(AREA, &["mem", "disks", "net"]);
        assert_eq!(rect_of(&layout, "proc"), Some(Rect::new(0, 8, 100, 22)));
    }

    #[test]
    fn too_narrow_to_sit_beside_them_the_spanning_box_goes_below_the_rows() {
        let narrow = Rect { width: 70, ..AREA };
        let layout = system(narrow, &[]);
        let net = rect_of(&layout, "net").expect("net");
        let proc = rect_of(&layout, "proc").expect("proc");
        assert_eq!(net.width, 70);
        assert_eq!((proc.x, proc.y, proc.width), (0, net.bottom(), 70));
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

    #[test]
    fn a_fixed_box_with_a_max_grows_toward_it_when_rows_are_spare() {
        let size = |id: &str| match id {
            "mac" => BoxSize {
                max_rows: Some(10),
                ..fixed(5, 30, 7)
            },
            "agents" | "tokens" => fixed(4, 30, 6),
            "github" => fixed(9, 30, 9),
            other => panic!("no box {other}"),
        };
        let layout = overview(Rect { height: 40, ..AREA }, &[], size);
        assert_eq!(rect_of(&layout, "mac").map(|rect| rect.height), Some(10));
        let short = overview(Rect { height: 22, ..AREA }, &[], size);
        assert_eq!(rect_of(&short, "mac").map(|rect| rect.height), Some(7));
    }

    #[test]
    fn a_yielding_box_gives_up_its_rows_before_the_rows_below_it() {
        let size = |id: &str| match id {
            "mac" => fixed(5, 30, 12),
            "agents" | "tokens" => fixed(4, 30, 8),
            other => overview_size(other),
        };
        let layout = overview(Rect { height: 25, ..AREA }, &[], size);
        assert_eq!(rect_of(&layout, "mac").map(|rect| rect.height), Some(8));
        assert_eq!(rect_of(&layout, "agents").map(|rect| rect.height), Some(8));
    }

    #[test]
    fn the_title_gap_adds_a_row_to_a_box_and_to_its_max() {
        let roomy = BoxSize {
            max_rows: Some(10),
            ..fixed(5, 30, 7)
        }
        .with_title_gap();
        assert_eq!(
            (roomy.rows, roomy.max_rows, roomy.min_rows),
            (Rows::Fixed(8), Some(11), 5)
        );
        assert_eq!(grow(6, 20, 2).with_title_gap().max_rows, None);
    }

    fn box_size() -> impl Strategy<Value = BoxSize> {
        (
            0..12_i32,
            0..90_i32,
            prop_oneof![(0..20_i32).prop_map(Rows::Fixed), Just(Rows::Grow)],
            prop::option::of(0..30_i32),
            prop::option::of(1..5_i32),
        )
            .prop_map(|(min_rows, min_columns, rows, max_rows, weight)| BoxSize {
                min_rows,
                min_columns,
                rows,
                max_rows,
                weight,
            })
    }

    fn overlaps_only_at_a_shared_wall(a: &Placed, b: &Placed) -> bool {
        let shared = a.rect.intersection(b.rect);
        if shared.area() == 0 {
            return true;
        }
        let wall = |left: &Placed, right: &Placed| {
            right.joins == Some(left.id)
                && left.rect.right() == right.rect.x + 1
                && shared.width == 1
        };
        wall(a, b) || wall(b, a)
    }

    proptest! {
        #![proptest_config(crate::ui::arb::config(2048))]

        #[test]
        fn placed_boxes_stay_in_the_area_and_never_overlap_but_at_a_joined_wall(
            tab in 0..TABS.len(),
            area in (0..4_u16, 0..4_u16, 0..260_u16, 0..90_u16)
                .prop_map(|(x, y, width, height)| Rect::new(x, y, width, height)),
            sizes in prop::collection::vec(box_size(), 8),
            narrow_rows in 0..4_i32,
            hidden in prop::collection::vec(any::<bool>(), 8),
        ) {
            let spec = &TABS[tab];
            let ids: Vec<&str> = spec.rows.iter().flat_map(|row| row.iter().copied()).collect();
            let hidden: HashSet<&str> = ids
                .iter()
                .zip(&hidden)
                .filter(|(_, hide)| **hide)
                .map(|(id, _)| *id)
                .collect();
            let sizer = |id: &str, columns: i32| {
                let at = ids.iter().position(|known| *known == id).expect("a box of the tab");
                let size = sizes[at];
                let squeezed = (100 - columns).clamp(0, 100) * narrow_rows / 100;
                BoxSize {
                    min_rows: size.min_rows + squeezed,
                    ..size
                }
            };
            let layout = layout_boxes(area, spec, &hidden, sizer);
            for (index, placed) in layout.placed.iter().enumerate() {
                prop_assert!(!hidden.contains(placed.id), "{} is hidden", placed.id);
                prop_assert!(!layout.dropped.contains(&placed.id), "{} is dropped", placed.id);
                if placed.rect.area() > 0 {
                    prop_assert_eq!(placed.rect.intersection(area), placed.rect, "{}", placed.id);
                }
                for other in &layout.placed[index + 1..] {
                    prop_assert!(placed.id != other.id);
                    prop_assert!(
                        overlaps_only_at_a_shared_wall(placed, other),
                        "{} {:?} and {} {:?}", placed.id, placed.rect, other.id, other.rect
                    );
                }
            }
            for id in &layout.dropped {
                prop_assert!(spec.drop.contains(id), "{} dropped", id);
            }
        }
    }
}
