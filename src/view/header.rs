//! The top rows: the brand, the tabs with the active one underlined, and the
//! greeting and clock on the right.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;

use crate::core::greeting::greeting;
use crate::core::num::{pad_start, slice16};
use crate::core::time::{local, month_name, weekday_name};
use crate::tabs::TABS;
use crate::ui::draw::Ink;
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

/// `Wednesday 9 December · 18:42`, in local time.
pub fn long_clock_text(now: f64) -> String {
    let Some(at) = local(now) else {
        return clock_text(now);
    };
    let hours = pad_start(&at.hours.to_string(), 2, "0");
    let minutes = pad_start(&at.minutes.to_string(), 2, "0");
    format!(
        "{} {} {} · {hours}:{minutes}",
        WEEKDAY_NAMES[at.weekday], at.date, MONTH_NAMES[at.month]
    )
}

const WEEKDAY_NAMES: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

const BRAND_GAP: i32 = 2;

/// `clock` is the time and the name to greet, `None` when a box shows them; `badge` is a tab's
/// index, a count drawn after its label, and the count's colour.
pub fn draw_header(
    buf: &mut Buffer,
    rect: Rect,
    tab: usize,
    clock: Option<(f64, Option<&str>)>,
    badge: Option<(usize, String, u32)>,
    look: &Inks,
    clicks: &mut Clicks,
) {
    let (left, y) = (i32::from(rect.x), i32::from(rect.y));
    text(buf, left, y, BRAND, &look.title, None);
    let mut x = left + i32::from(width_of(BRAND)) + BRAND_GAP;
    for (index, spec) in TABS.iter().enumerate() {
        let active = index == tab;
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
        let mut end = text(buf, x + 2, y, &rest, label, None);
        if let Some((_, count, color)) = badge.as_ref().filter(|(at, ..)| *at == index) {
            let ink = Ink {
                fg: Some(*color),
                modifier: Modifier::BOLD,
                ..*label
            };
            end = text(buf, end, y, count, &ink, None);
            end = text(buf, end, y, " ", label, None);
        }
        let width = end - x;
        if active && rect.height > 1 {
            let underline = "▔".repeat((width - 2).max(0) as usize);
            text(buf, x + 1, y + 1, &underline, &look.tab_underline, None);
        }
        clicks.on_cells(
            x,
            y,
            width,
            i32::from(rect.height),
            Action::SelectTab(index),
        );
        x = end;
    }
    let Some((now, name)) = clock else {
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
