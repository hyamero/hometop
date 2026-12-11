//! The top rows (`header.ts`): the brand, the tabs with the active one underlined, and the
//! greeting and clock on the right.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::core::greeting::greeting;
use crate::core::num::{pad_start, slice16};
use crate::core::time::{local, month_name, weekday_name};
use crate::tabs::TABS;
use crate::ui::text::{text, width_of};
use crate::view::clicks::{Action, Clicks};
use crate::view::palette::Inks;

const BRAND: &str = " hometop ";

/// `Wed 9 Dec 18:42`, in local time.
pub fn clock_text(now: f64) -> String {
    let at = local(now);
    let number = |pick: fn(&crate::core::time::Local) -> u32| {
        at.as_ref()
            .map_or("NaN".to_string(), |at| pick(at).to_string())
    };
    let hours = pad_start(&number(|at| at.hours), 2, "0");
    let minutes = pad_start(&number(|at| at.minutes), 2, "0");
    let date = number(|at| at.date);
    format!(
        "{} {date} {} {hours}:{minutes}",
        weekday_name(now),
        month_name(now)
    )
}

pub fn draw_header(
    buf: &mut Buffer,
    rect: Rect,
    tab: usize,
    now: Option<f64>,
    name: Option<&str>,
    look: &Inks,
    clicks: &mut Clicks,
) {
    let (left, y) = (i32::from(rect.x), i32::from(rect.y));
    text(buf, left, y, BRAND, &look.title, None);
    let mut x = left + i32::from(width_of(BRAND)) + 1;
    for (index, spec) in TABS.iter().enumerate() {
        let active = index == tab;
        let width = i32::from(width_of(spec.label)) + 2;
        let (label, hotkey) = if active {
            (&look.tab_active, &look.tab_active_hotkey)
        } else {
            (&look.tab, &look.tab_hotkey)
        };
        text(buf, x, y, " ", label, None);
        text(
            buf,
            x + 1,
            y,
            &slice16(spec.label, 0, Some(1)),
            hotkey,
            None,
        );
        let rest = format!("{} ", slice16(spec.label, 1, None));
        text(buf, x + 2, y, &rest, label, None);
        if active && rect.height > 1 {
            let underline = "▔".repeat(width as usize);
            text(buf, x, y + 1, &underline, &look.tab_underline, None);
        }
        clicks.on_cells(
            x,
            y,
            width,
            i32::from(rect.height),
            Action::SelectTab(index),
        );
        x += width;
    }
    let Some(now) = now else {
        return;
    };
    let clock = clock_text(now);
    let clock_width = i32::from(width_of(&clock));
    let right_edge = left + i32::from(rect.width) - 1;
    let prefixes = match name {
        Some(name) => vec![
            format!("{} · ", greeting(now, name)),
            format!("{name} · "),
            String::new(),
        ],
        None => vec![String::new()],
    };
    let fits = |prefix: &&String| right_edge - i32::from(width_of(prefix)) - clock_width > x;
    let Some(prefix) = prefixes.iter().find(fits) else {
        return;
    };
    let start = right_edge - i32::from(width_of(prefix)) - clock_width;
    let clock_x = text(buf, start, y, prefix, &look.muted, None);
    text(buf, clock_x, y, &clock, &look.clock, None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_reads_like_0_1_0s() {
        assert_eq!(clock_text(1796841720000.0), "Wed 9 Dec 18:42");
        assert_eq!(clock_text(f64::NAN), " NaN  NaN:NaN");
    }
}
