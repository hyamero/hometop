//! Line charts drawn as braille dots, with axes, a legend and a hover crosshair.

use std::collections::BTreeMap;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::core::color::mix;
use crate::core::jsmath;
use crate::core::num::{js_max, js_round, js_sort_by};
use crate::ui::text::{text, width_of};
use crate::view::braille::{braille_bits, braille_glyph};
use crate::view::clicks::Clicks;
use crate::view::frame::{BoxTitle, draw_box_frame};
use crate::view::hover::{Hover, Tip, TipLine};
use crate::view::palette::{BACKGROUND, GRID_DOTS, Inks, PANEL, WHITE, color_ink};

const TICK_SHARES: [f64; 4] = [1.0, 0.75, 0.5, 0.25];
/// Rows far outside any screen: `text` ignores them, as it does JS's NaN and infinite rows.
const OFF_SCREEN: i32 = 1_000_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    pub name: String,
    pub color: u32,
    pub values: Vec<f64>,
    pub legend: Option<String>,
}

pub struct ChartSpec<'a> {
    pub series: Vec<Series>,
    pub format: &'a dyn Fn(f64) -> String,
    pub point_label: &'a dyn Fn(usize) -> String,
    pub axis: Vec<String>,
    pub ceiling: Option<f64>,
    pub extra: Option<&'a dyn Fn(usize) -> Vec<TipLine>>,
    pub style: ChartStyle,
}

/// Which row a gridline takes when its value falls on the line between two rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TickRow {
    Below,
    Above,
}

/// What the dots fade toward at the floor of the plot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glow {
    Panel,
    Background,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartStyle {
    /// Each series sits on top of the ones before it, under a ceiling taken from their sum.
    pub stacked: bool,
    /// Shares of the ceiling that get a gridline and a label.
    pub ticks: &'static [f64],
    pub glow: Glow,
    /// Blank columns between the widest tick label and the plot.
    pub label_gap: i32,
    pub tick_row: TickRow,
    /// Gridlines carry their value at the left and a time axis runs beneath.
    pub labelled: bool,
}

impl ChartStyle {
    pub const CLASSIC: ChartStyle = ChartStyle {
        stacked: false,
        ticks: &TICK_SHARES,
        glow: Glow::Panel,
        label_gap: 1,
        tick_row: TickRow::Below,
        labelled: true,
    };
    pub const RESTYLED: ChartStyle = ChartStyle {
        stacked: true,
        ticks: &[1.0, 0.5],
        glow: Glow::Background,
        label_gap: 2,
        tick_row: TickRow::Above,
        labelled: true,
    };
}

/// `row` counts from the top: the bottom row sits at 35 % strength and the top row at full colour.
pub fn glow(color: u32, row: usize, rows: usize) -> u32 {
    let floor = rows.saturating_sub(1);
    let height = floor.saturating_sub(row) as f64 / floor.max(1) as f64;
    mix(mix(color, BACKGROUND, 0.65), color, height)
}

/// The plot area in cells; unlike a `Rect` its numbers may be negative before the size checks.
#[derive(Clone, Copy)]
struct Plot {
    x: i32,
    y: i32,
    columns: i32,
    rows: i32,
}

pub fn nice_ceiling(peak: f64) -> f64 {
    if peak <= 0.0 {
        return 1.0;
    }
    let power = jsmath::pow(10.0, jsmath::log10(peak).floor());
    for step in [1.0, 2.0, 2.5, 5.0, 10.0] {
        if step * power >= peak {
            return step * power;
        }
    }
    10.0 * power
}

pub fn resample(values: &[f64], width: i64) -> Vec<f64> {
    let Some(&newest) = values.last() else {
        return Vec::new();
    };
    if width <= 0 {
        return Vec::new();
    }
    if values.len() == 1 || width == 1 {
        return vec![newest; width as usize];
    }
    (0..width)
        .map(|column| {
            let at = (column * (values.len() as i64 - 1)) as f64 / (width - 1) as f64;
            let low = at.floor();
            let share = at - low;
            let from = values.get(low as usize).copied().unwrap_or(0.0);
            if share == 0.0 {
                from
            } else {
                let next = values.get(low as usize + 1).copied().unwrap_or(from);
                from + (next - from) * share
            }
        })
        .collect()
}

fn peak_of(values: &[f64]) -> f64 {
    values.iter().fold(0.0, |peak, &value| js_max(peak, value))
}

fn point_count(spec: &ChartSpec) -> i32 {
    spec.series
        .iter()
        .map(|series| series.values.len())
        .max()
        .unwrap_or(0) as i32
}

fn cell_index(value: f64) -> i32 {
    if value.is_nan() {
        -OFF_SCREEN
    } else {
        value.clamp(-f64::from(OFF_SCREEN), f64::from(OFF_SCREEN)) as i32
    }
}

fn column_of(index: i32, points: i32, plot: Plot) -> i32 {
    let offset = if points > 1 {
        js_round(f64::from(index * (plot.columns - 1)) / f64::from(points - 1)) as i32
    } else {
        plot.columns - 1
    };
    plot.x + offset
}

fn index_at(x: i32, points: i32, plot: Plot) -> i32 {
    if points <= 1 {
        return 0;
    }
    let across = f64::from((x - plot.x) * (points - 1)) / f64::from((plot.columns - 1).max(1));
    (js_round(across) as i32).min(points - 1).max(0)
}

fn tick_row(plot: Plot, share: f64, rule: TickRow) -> i32 {
    match rule {
        TickRow::Below => {
            (f64::from(plot.y + plot.rows) - share * f64::from(plot.rows)).floor() as i32
        }
        TickRow::Above => {
            let from_top = (1.0 - share) * f64::from(plot.rows);
            plot.y + (from_top.ceil() as i32 - 1).max(0)
        }
    }
}

fn draw_grid(buf: &mut Buffer, plot: Plot, style: ChartStyle) {
    let dots = color_ink(GRID_DOTS);
    for &share in style.ticks {
        let y = plot.y.max(tick_row(plot, share, style.tick_row));
        for x in (plot.x + 1..plot.x + plot.columns).step_by(2) {
            text(buf, x, y, "·", &dots, None);
        }
    }
}

fn draw_axes(
    buf: &mut Buffer,
    area: Rect,
    plot: Plot,
    ceiling: f64,
    spec: &ChartSpec,
    look: &Inks,
) {
    let mut labelled = Vec::new();
    let ticks = if spec.style.labelled {
        spec.style.ticks
    } else {
        &[]
    };
    for &share in ticks {
        let row = tick_row(plot, share, spec.style.tick_row);
        let label = (spec.format)(ceiling * share);
        if row < plot.y || row >= plot.y + plot.rows || labelled.contains(&row) {
            continue;
        }
        labelled.push(row);
        let x = plot.x - spec.style.label_gap - i32::from(width_of(&label));
        text(buf, x, row, &label, &look.faint, None);
    }
    let axis_y = plot.y + plot.rows;
    if axis_y >= i32::from(area.y) + i32::from(area.height) {
        return;
    }
    let last = spec.axis.len() as f64 - 1.0;
    for (index, label) in spec.axis.iter().enumerate() {
        let share = if spec.axis.len() > 1 {
            index as f64 / last
        } else {
            1.0
        };
        let width = i32::from(width_of(label));
        let center = plot.x + js_round(share * f64::from(plot.columns - 1)) as i32;
        let beside = center - (f64::from(width - 1) * share).floor() as i32;
        let x = plot.x.max((plot.x + plot.columns - width).min(beside));
        text(buf, x, axis_y, label, &look.faint, None);
    }
}

fn row_of_value(plot: Plot, value: f64, ceiling: f64) -> i32 {
    let dots = js_round(js_max(0.0, value) / ceiling * f64::from(plot.rows) * 4.0);
    let above = js_max(0.0, (dots / 4.0).ceil() - 1.0);
    cell_index(f64::from(plot.y + plot.rows - 1) - above)
}

struct Marker {
    value: f64,
    color: u32,
}

fn draw_crosshair(
    buf: &mut Buffer,
    plot: Plot,
    x: i32,
    markers: &[Marker],
    ceiling: f64,
    look: &Inks,
) {
    let tallest = markers
        .iter()
        .fold(0.0, |top, marker| js_max(top, marker.value));
    let data_top = if tallest > 0.0 {
        row_of_value(plot, tallest, ceiling)
    } else {
        plot.y + plot.rows
    };
    for y in plot.y..data_top {
        text(buf, x, y, "│", &look.faint, None);
    }
    for marker in markers.iter().filter(|marker| marker.value > 0.0) {
        let y = row_of_value(plot, marker.value, ceiling);
        text(
            buf,
            x,
            y,
            "●",
            &color_ink(mix(marker.color, WHITE, 0.4)),
            None,
        );
    }
}

/// Dots fade toward the floor, so a column brightens as it climbs.
fn shade(toward: Glow, color: u32, row: i32, plot: Plot) -> u32 {
    let row_in_plot = row - plot.y;
    match toward {
        Glow::Panel => {
            let height = f64::from(plot.rows - row_in_plot) / f64::from(plot.rows);
            mix(mix(color, PANEL, 0.6), color, height)
        }
        Glow::Background => glow(color, row_in_plot as usize, plot.rows as usize),
    }
}

/// Running totals per series, each padded at the left to `points` so the newest samples line up.
fn stacked_totals(series: &[Series], points: i32) -> Vec<Vec<f64>> {
    let mut below = vec![0.0; points as usize];
    series
        .iter()
        .map(|entry| {
            let start = below.len() - entry.values.len();
            for (total, value) in below[start..].iter_mut().zip(&entry.values) {
                *total += value;
            }
            below.clone()
        })
        .collect()
}

/// A series' braille dots, and the colour they take.
struct Layer {
    grid: Vec<Vec<u32>>,
    color: u32,
}

/// Shorter series come last, so they draw in front.
fn overlapping_layers(plot: Plot, spec: &ChartSpec, points: i32, ceiling: f64) -> Vec<Layer> {
    let mut tallest_first: Vec<&Series> = spec.series.iter().collect();
    js_sort_by(&mut tallest_first, |a, b| {
        peak_of(&b.values) - peak_of(&a.values)
    });
    tallest_first
        .into_iter()
        .map(|series| {
            let share = f64::from(plot.columns) * series.values.len() as f64 / f64::from(points);
            let columns = (js_round(share) as i64).max(1);
            Layer {
                grid: braille_bits(
                    &resample(&series.values, columns * 2),
                    ceiling,
                    plot.rows as usize,
                ),
                color: series.color,
            }
        })
        .collect()
}

/// Each series keeps only the dots above the series beneath it; the lowest series comes last,
/// so a cell two series share takes its colour.
fn stacked_layers(plot: Plot, spec: &ChartSpec, points: i32, ceiling: f64) -> Vec<Layer> {
    let bits_of = |totals: &[f64]| {
        braille_bits(
            &resample(totals, i64::from(plot.columns) * 2),
            ceiling,
            plot.rows as usize,
        )
    };
    let tops: Vec<Vec<Vec<u32>>> = stacked_totals(&spec.series, points)
        .iter()
        .map(|totals| bits_of(totals))
        .collect();
    let mut layers: Vec<Layer> = spec
        .series
        .iter()
        .enumerate()
        .map(|(index, series)| {
            let mut grid = tops[index].clone();
            if let Some(below) = index.checked_sub(1).map(|under| &tops[under]) {
                for (line, under) in grid.iter_mut().zip(below) {
                    for (bits, under) in line.iter_mut().zip(under) {
                        *bits &= !under;
                    }
                }
            }
            Layer {
                grid,
                color: series.color,
            }
        })
        .collect();
    layers.reverse();
    layers
}

/// A cell several layers share holds all their dots in the colour of the last of them.
fn draw_series(buf: &mut Buffer, plot: Plot, spec: &ChartSpec, points: i32, ceiling: f64) {
    let screen_columns = i64::from(buf.area.width);
    let layers = if spec.style.stacked {
        stacked_layers(plot, spec, points, ceiling)
    } else {
        overlapping_layers(plot, spec, points, ceiling)
    };
    let mut cells: BTreeMap<i64, (u32, u32)> = BTreeMap::new();
    for Layer { grid, color } in layers {
        for (row, line) in grid.iter().enumerate() {
            let first_x = i64::from(plot.x + plot.columns) - line.len() as i64;
            for (cell, &bits) in line.iter().enumerate() {
                if bits == 0 {
                    continue;
                }
                let key = (i64::from(plot.y) + row as i64) * screen_columns + first_x + cell as i64;
                let before = cells.get(&key).map_or(0, |&(bits, _)| bits);
                cells.insert(key, (bits | before, color));
            }
        }
    }
    for (key, (bits, color)) in cells {
        let y = key.div_euclid(screen_columns) as i32;
        let x = key.rem_euclid(screen_columns) as i32;
        let glyph = braille_glyph(bits).to_string();
        let ink = color_ink(shade(spec.style.glow, color, y, plot));
        text(buf, x, y, &glyph, &ink, None);
    }
}

pub fn plot_chart(buf: &mut Buffer, hover: &mut Hover, area: Rect, spec: &ChartSpec, look: &Inks) {
    let points = point_count(spec);
    let totals = if spec.style.stacked {
        stacked_totals(&spec.series, points)
    } else {
        Vec::new()
    };
    let peak = match totals.last() {
        Some(sum) => peak_of(sum),
        None => spec
            .series
            .iter()
            .flat_map(|series| &series.values)
            .fold(0.0, |top, &value| js_max(top, value)),
    };
    let ceiling = spec.ceiling.unwrap_or_else(|| nice_ceiling(peak));
    let widest = spec
        .style
        .ticks
        .iter()
        .filter(|_| spec.style.labelled)
        .map(|&share| i32::from(width_of(&(spec.format)(ceiling * share))))
        .max()
        .unwrap_or(0);
    let label_width = widest + spec.style.label_gap;
    let plot = Plot {
        x: i32::from(area.x) + label_width,
        y: i32::from(area.y),
        columns: i32::from(area.width) - label_width,
        rows: i32::from(area.height) - i32::from(spec.style.labelled),
    };
    if plot.columns < 4 || plot.rows < 1 || points == 0 {
        return;
    }
    draw_grid(buf, plot, spec.style);
    draw_series(buf, plot, spec, points, ceiling);
    let pointer_rect = Rect::new(
        plot.x as u16,
        plot.y as u16,
        plot.columns as u16,
        plot.rows as u16 + 1,
    );
    let pointer = hover.pointer_in(pointer_rect);
    let index = pointer.map_or(-1, |(x, _)| index_at(x, points, plot));
    let shown: Vec<(usize, &Series, f64)> = spec
        .series
        .iter()
        .enumerate()
        .filter_map(|(order, series)| {
            let at = index - (points - series.values.len() as i32);
            let value = usize::try_from(at)
                .ok()
                .and_then(|at| series.values.get(at))?;
            Some((order, series, *value))
        })
        .collect();
    if pointer.is_some() {
        let markers: Vec<Marker> = shown
            .iter()
            .filter(|&&(_, _, value)| !spec.style.stacked || value > 0.0)
            .map(|&(order, series, value)| Marker {
                value: if spec.style.stacked {
                    totals[order][index as usize]
                } else {
                    value
                },
                color: series.color,
            })
            .collect();
        draw_crosshair(
            buf,
            plot,
            column_of(index, points, plot),
            &markers,
            ceiling,
            look,
        );
    }
    draw_axes(buf, area, plot, ceiling, spec, look);
    if pointer.is_some() {
        let index = index as usize;
        let mut lines: Vec<TipLine> = shown
            .iter()
            .map(|&(_, series, value)| TipLine {
                label: series.name.clone(),
                value: (spec.format)(value),
                color: Some(series.color),
            })
            .collect();
        lines.extend(spec.extra.map(|extra| extra(index)).unwrap_or_default());
        hover.show(Tip {
            title: (spec.point_label)(index),
            lines,
        });
    }
}

pub fn draw_legend(buf: &mut Buffer, rect: Rect, title_end: i32, series: &[Series], look: &Inks) {
    let name_of = |entry: &Series| entry.legend.clone().unwrap_or_else(|| entry.name.clone());
    let width: i32 = series
        .iter()
        .map(|entry| i32::from(width_of(&name_of(entry))) + 4)
        .sum::<i32>()
        + 1;
    let mut x = i32::from(rect.x) + i32::from(rect.width) - 2 - width;
    if x < title_end + 1 {
        return;
    }
    let y = i32::from(rect.y);
    for entry in series {
        x = text(buf, x, y, "  ", &look.muted, None);
        x = text(buf, x, y, "●", &color_ink(entry.color), None);
        x = text(
            buf,
            x,
            y,
            &format!(" {}", name_of(entry)),
            &look.muted,
            None,
        );
    }
    text(buf, x, y, " ", &look.muted, None);
}

pub fn draw_chart(
    buf: &mut Buffer,
    clicks: &mut Clicks,
    hover: &mut Hover,
    rect: Rect,
    title: &BoxTitle,
    spec: &ChartSpec,
    look: &Inks,
) {
    let inner = draw_box_frame(buf, rect, title, look, clicks);
    draw_legend(buf, rect, inner.title_end, &spec.series, look);
    let area = Rect {
        y: inner.rect.y + 1,
        height: inner.rect.height.saturating_sub(1),
        ..inner.rect
    };
    plot_chart(buf, hover, area, spec, look);
}

#[cfg(test)]
mod tests {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;

    use super::*;
    use crate::ui::draw::rgb_of;
    use crate::ui::screen::Screen;
    use crate::view::clicks::Clicks;
    use crate::view::expected::assert_scene;
    use crate::view::frame::BoxTitle;
    use crate::view::hover::{Hover, TipLine};
    use crate::view::palette::{BLUE, GREEN, inks};

    #[test]
    fn nice_ceiling_rounds_up_to_1_2_2_5_or_5_times_a_power_of_ten() {
        assert_eq!(nice_ceiling(0.0), 1.0);
        assert_eq!(nice_ceiling(7.0), 10.0);
        assert_eq!(nice_ceiling(1.7e6), 2e6);
        assert_eq!(nice_ceiling(2.2e3), 2.5e3);
        assert_eq!(nice_ceiling(41.0), 50.0);
        assert_eq!(nice_ceiling(-3.0), 1.0);
        assert_eq!(nice_ceiling(100.0), 100.0);
        assert!(nice_ceiling(f64::NAN).is_nan());
    }

    #[test]
    fn resample_stretches_or_squeezes_values_to_a_width() {
        assert_eq!(resample(&[0.0, 10.0], 5), [0.0, 2.5, 5.0, 7.5, 10.0]);
        assert_eq!(resample(&[0.0, 5.0, 10.0, 5.0, 0.0], 3), [0.0, 10.0, 0.0]);
        assert_eq!(resample(&[4.0], 3), [4.0, 4.0, 4.0]);
        assert_eq!(resample(&[1.0, 2.0], 1), [2.0]);
        assert!(resample(&[], 3).is_empty());
        assert!(resample(&[1.0], 0).is_empty());
    }

    fn format_plain(value: f64) -> String {
        crate::core::num::js_number_string(value)
    }

    fn format_millions(value: f64) -> String {
        format!("{}M", crate::core::num::to_fixed(value, 0))
    }

    fn one_series() -> (Vec<Series>, Vec<String>) {
        let series = vec![Series {
            name: "a".to_string(),
            color: 0x52a8ff,
            values: vec![50.0; 20],
            legend: None,
        }];
        (series, vec!["old".to_string(), "new".to_string()])
    }

    fn two_series() -> Vec<Series> {
        vec![
            Series {
                name: "Claude".to_string(),
                color: 0xffb224,
                values: vec![1.0, 5.0, 3.0, 8.0, 2.0, 9.0, 4.0, 6.0, 7.0, 3.0],
                legend: None,
            },
            Series {
                name: "Codex".to_string(),
                color: 0x52a8ff,
                values: vec![0.0, 2.0, 1.0, 1.0, 4.0, 3.0],
                legend: Some("Codex".to_string()),
            },
        ]
    }

    fn point_label(index: usize) -> String {
        format!("pt {index}")
    }

    fn day_label(index: usize) -> String {
        format!("day {index}")
    }

    fn total(index: usize) -> Vec<TipLine> {
        vec![TipLine {
            label: "total".to_string(),
            value: index.to_string(),
            color: None,
        }]
    }

    fn plot_scene(
        spec: &ChartSpec,
        columns: u16,
        rows: u16,
        pointer: Option<(u16, u16)>,
    ) -> Buffer {
        let mut buf = Buffer::empty(Rect::new(0, 0, columns, rows));
        let mut hover = Hover::default();
        hover.begin(pointer);
        let area = buf.area;
        plot_chart(&mut buf, &mut hover, area, spec, inks());
        hover.draw_tip(&mut buf, inks());
        buf
    }

    fn spec_one<'a>(series: Vec<Series>, axis: Vec<String>) -> ChartSpec<'a> {
        ChartSpec {
            series,
            format: &format_plain,
            point_label: &point_label,
            axis,
            ceiling: Some(100.0),
            extra: None,
            style: ChartStyle::CLASSIC,
        }
    }

    fn spec_two<'a>() -> ChartSpec<'a> {
        ChartSpec {
            series: two_series(),
            format: &format_millions,
            point_label: &day_label,
            axis: ["a", "b", "c"].map(String::from).to_vec(),
            ceiling: None,
            extra: Some(&total),
            style: ChartStyle::CLASSIC,
        }
    }

    #[test]
    fn a_half_full_series_fills_the_lower_half_with_dots_that_brighten_toward_the_top() {
        let (series, axis) = one_series();
        let buf = plot_scene(&spec_one(series, axis), 30, 9, None);
        assert_scene(&buf, "charts", "one");
        let brightness = |y: u16| {
            let color = crate::ui::draw::rgb_of(buf[(10, y)].fg).expect("a colour");
            (color >> 16) + ((color >> 8) & 255) + (color & 255)
        };
        assert!(brightness(4) > brightness(7));
    }

    #[test]
    fn hovering_a_chart_draws_a_crosshair_a_marker_and_the_points_tip() {
        let (series, axis) = one_series();
        let buf = plot_scene(&spec_one(series, axis), 30, 9, Some((10, 5)));
        assert_scene(&buf, "charts", "one_hover");
    }

    #[test]
    fn two_series_draw_the_shorter_in_front_with_an_axis_and_nice_ceiling() {
        let buf = plot_scene(&spec_two(), 44, 12, None);
        assert_scene(&buf, "charts", "two");
    }

    #[test]
    fn hovering_two_series_lists_both_values_and_the_extra_lines() {
        let buf = plot_scene(&spec_two(), 44, 12, Some((30, 6)));
        assert_scene(&buf, "charts", "two_hover");
    }

    fn chart_scene(columns: u16, name: &str, pointer: Option<(u16, u16)>) -> Buffer {
        let mut buf = Buffer::empty(Rect::new(0, 0, columns, 12));
        let mut hover = Hover::default();
        let mut clicks = Clicks::default();
        hover.begin(pointer);
        let title = BoxTitle {
            number: (columns == 40).then_some(2),
            name,
            ..BoxTitle::default()
        };
        let area = buf.area;
        draw_chart(
            &mut buf,
            &mut clicks,
            &mut hover,
            area,
            &title,
            &spec_two(),
            inks(),
        );
        hover.draw_tip(&mut buf, inks());
        buf
    }

    #[test]
    fn a_chart_sits_in_a_titled_box() {
        let buf = chart_scene(40, "tokens · per day", None);
        assert_scene(&buf, "charts", "chart");
    }

    #[test]
    fn the_legend_sits_at_the_right_of_the_title_row_when_it_fits() {
        let buf = chart_scene(70, "tok", None);
        assert_scene(&buf, "charts", "chart_wide");
    }

    #[test]
    fn the_legend_never_covers_a_charts_title() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 30, 3));
        let area = buf.area;
        draw_legend(&mut buf, area, 20, &two_series(), inks());
        assert_eq!(Screen::from_buffer(&buf).text[0], "");
    }

    #[test]
    fn charts_draw_their_series_in_braille_dots_not_blocks() {
        let screen = Screen::from_buffer(&plot_scene(&spec_two(), 44, 12, None))
            .text
            .join("\n");
        assert!(
            screen
                .chars()
                .any(|c| ('\u{2801}'..='\u{28ff}').contains(&c))
        );
        assert!(!screen.chars().any(|c| "▀▁▂▃▄▅▆▇█".contains(c)));
    }

    #[test]
    fn a_short_chart_labels_each_axis_row_once() {
        let spec = ChartSpec {
            series: vec![Series {
                name: "a".to_string(),
                color: 0xffffff,
                values: vec![10.0; 8],
                legend: None,
            }],
            format: &format_plain,
            point_label: &point_label,
            axis: Vec::new(),
            ceiling: Some(100.0),
            extra: None,
            style: ChartStyle::CLASSIC,
        };
        let text = Screen::from_buffer(&plot_scene(&spec, 20, 3, None)).text;
        assert_eq!(text.iter().filter(|row| row.starts_with("100")).count(), 1);
        assert!(!text.join("\n").contains("75"));
    }

    #[test]
    fn a_shorter_series_lines_up_with_the_others_at_the_newest_sample() {
        let mut series = two_series();
        series[0].values = vec![60.0; 110];
        series[1].values = vec![60.0; 40];
        series[1].legend = None;
        let spec = ChartSpec {
            series,
            ceiling: Some(100.0),
            extra: None,
            ..spec_two()
        };
        let buf = plot_scene(&spec, 120, 12, Some((118, 8)));
        let text = Screen::from_buffer(&buf).text.join("\n");
        assert!(text.contains("● Claude"), "{text}");
        assert!(text.contains("● Codex"), "{text}");
    }

    #[test]
    fn a_chart_too_small_to_plot_draws_nothing() {
        let (series, axis) = one_series();
        let buf = plot_scene(&spec_one(series, axis), 7, 3, None);
        assert!(Screen::from_buffer(&buf).text.iter().all(String::is_empty));
    }

    fn fg_at(buf: &Buffer, x: u16, y: u16) -> u32 {
        rgb_of(buf[(x, y)].fg).expect("a colour")
    }

    #[test]
    fn glow_runs_from_floor_to_full() {
        assert_eq!(glow(GREEN, 3, 4), mix(GREEN, BACKGROUND, 0.65));
        assert_eq!(glow(GREEN, 0, 4), GREEN);
        assert_eq!(mix(GREEN, BACKGROUND, 0.65), 0x26432e);
    }

    fn stacked_spec<'a>() -> ChartSpec<'a> {
        let series = [GREEN, BLUE]
            .iter()
            .enumerate()
            .map(|(index, &color)| Series {
                name: format!("s{index}"),
                color,
                values: vec![4.0; 8],
                legend: None,
            })
            .collect();
        ChartSpec {
            series,
            format: &format_plain,
            point_label: &point_label,
            axis: Vec::new(),
            ceiling: None,
            extra: None,
            style: ChartStyle::RESTYLED,
        }
    }

    #[test]
    fn stacked_series_share_the_sum_ceiling() {
        let buf = plot_scene(&stacked_spec(), 20, 5, None);
        let text = Screen::from_buffer(&buf).text;
        assert!(text[0].starts_with("10 "), "{text:?}");
        assert_eq!(fg_at(&buf, 10, 0), glow(BLUE, 0, 4));
        assert_eq!(fg_at(&buf, 10, 1), glow(BLUE, 1, 4));
        assert_eq!(fg_at(&buf, 10, 2), glow(GREEN, 2, 4));
        assert_eq!(fg_at(&buf, 10, 3), glow(GREEN, 3, 4));
        assert_eq!(buf[(10, 0)].symbol(), "⣀");
        assert_eq!(buf[(10, 2)].symbol(), "⣿");
    }

    #[test]
    fn restyled_ticks_are_full_and_half() {
        let spec = ChartSpec {
            series: vec![Series {
                name: "a".to_string(),
                color: GREEN,
                values: vec![10.0; 8],
                legend: None,
            }],
            format: &format_plain,
            point_label: &point_label,
            axis: Vec::new(),
            ceiling: Some(100.0),
            extra: None,
            style: ChartStyle::RESTYLED,
        };
        let buf = plot_scene(&spec, 20, 9, None);
        let text = Screen::from_buffer(&buf).text;
        let labelled: Vec<usize> = (0..8)
            .filter(|&row| text[row].chars().take(3).any(|c| c.is_ascii_digit()))
            .collect();
        assert_eq!(
            labelled,
            [0, 3],
            "the half line sits just above its value: {text:?}"
        );
        assert!(text[0].starts_with("100   ·"), "{text:?}");
        assert!(text[3].starts_with(" 50   ·"), "{text:?}");
        for y in 0..8u16 {
            for x in 3..20u16 {
                let dotted = (y == 0 || y == 3) && x >= 6 && x % 2 == 0;
                assert_eq!(buf[(x, y)].symbol() == "·", dotted, "({x}, {y}) {text:?}");
                if dotted {
                    assert_eq!(fg_at(&buf, x, y), GRID_DOTS);
                }
            }
        }
    }

    #[test]
    fn stacked_markers_sit_at_the_running_totals_and_the_tip_lists_each_series() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 20, 5));
        let mut hover = Hover::default();
        hover.begin(Some((10, 3)));
        let area = buf.area;
        plot_chart(&mut buf, &mut hover, area, &stacked_spec(), inks());
        assert_eq!(buf[(10, 0)].symbol(), "●");
        assert_eq!(fg_at(&buf, 10, 0), mix(BLUE, WHITE, 0.4));
        assert_eq!(buf[(10, 2)].symbol(), "●");
        assert_eq!(fg_at(&buf, 10, 2), mix(GREEN, WHITE, 0.4));
        hover.draw_tip(&mut buf, inks());
        let text = Screen::from_buffer(&buf).text.join("\n");
        assert!(text.contains("s0") && text.contains("s1"), "{text}");
    }

    /// History stacks 30 days over a plot many dot columns wide: each running total is stretched
    /// linearly, so the boundary between series slopes and the top of a constant sum stays flat.
    #[test]
    fn a_short_stacked_series_stretches_across_the_plot_without_gaps() {
        let layer = |color: u32, values: Vec<f64>| Series {
            name: format!("{color:06x}"),
            color,
            values,
            legend: None,
        };
        let spec = ChartSpec {
            series: vec![
                layer(GREEN, vec![1.0, 3.0, 1.0]),
                layer(BLUE, vec![3.0, 1.0, 3.0]),
            ],
            format: &format_plain,
            point_label: &point_label,
            axis: Vec::new(),
            ceiling: Some(4.0),
            extra: None,
            style: ChartStyle::RESTYLED,
        };
        let buf = plot_scene(&spec, 24, 5, None);
        let first = (0..24u16)
            .find(|&x| buf[(x, 3)].symbol() != " ")
            .expect("a plotted column");
        for x in first..24 {
            let mut lower_seen = false;
            for y in 0..4u16 {
                assert_eq!(buf[(x, y)].symbol(), "⣿", "({x}, {y})");
                let color = fg_at(&buf, x, y);
                let lower = color == glow(GREEN, usize::from(y), 4);
                assert!(
                    lower || color == glow(BLUE, usize::from(y), 4),
                    "({x}, {y})"
                );
                assert!(lower || !lower_seen, "({x}, {y}) upper below lower");
                lower_seen |= lower;
            }
        }
        let middle = first + (24 - first) / 2;
        assert_eq!(fg_at(&buf, middle, 0), glow(BLUE, 0, 4));
        assert_eq!(fg_at(&buf, middle, 1), glow(GREEN, 1, 4));
        assert_eq!(fg_at(&buf, first, 2), glow(BLUE, 2, 4));
        assert_eq!(fg_at(&buf, first, 3), glow(GREEN, 3, 4));
    }
}
