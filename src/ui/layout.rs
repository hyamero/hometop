//! tui's `app/frame.js` rect maths: `splitNumbers`, `center` (via `align`) and `inset`.

use ratatui::layout::Rect;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Rows,
    Columns,
}

/// Splits `rect` into rows or columns. A positive size is that many cells; a negative one is a
/// share of what's left after the cells and gaps, and the last share takes the rounding.
pub fn split(rect: Rect, dir: Dir, sizes: &[i32], gap: u16) -> Vec<Rect> {
    let total = i64::from(match dir {
        Dir::Rows => rect.height,
        Dir::Columns => rect.width,
    });
    let gap = i64::from(gap);
    let mut fixed = gap * (sizes.len() as i64 - 1).max(0);
    let mut shares = 0_i64;
    for &size in sizes {
        if size >= 0 {
            fixed += i64::from(size);
        } else {
            shares -= i64::from(size);
        }
    }
    let left = (total - fixed).max(0);
    let mut out = Vec::with_capacity(sizes.len());
    let mut at = 0_i64;
    let mut given = 0_i64;
    for (index, &size) in sizes.iter().enumerate() {
        let size = i64::from(size);
        let mut length = if size >= 0 {
            size
        } else {
            (left * -size).div_euclid(shares.max(1))
        };
        if size < 0 {
            given += length;
            if fixed_after(sizes, index + 1) {
                length += left - given;
            }
        }
        length = length.min(total - at).max(0);
        out.push(match dir {
            Dir::Rows => Rect::new(
                rect.x,
                cell(i64::from(rect.y) + at),
                rect.width,
                cell(length),
            ),
            Dir::Columns => Rect::new(
                cell(i64::from(rect.x) + at),
                rect.y,
                cell(length),
                rect.height,
            ),
        });
        at += length + gap;
    }
    out
}

/// Whether every size from `start` on is a fixed count of cells.
fn fixed_after(sizes: &[i32], start: usize) -> bool {
    sizes[start..].iter().all(|&size| size >= 0)
}

fn cell(value: i64) -> u16 {
    value.clamp(0, i64::from(u16::MAX)) as u16
}

/// A rect of `columns` by `rows` centered in `rect`, floored and clipped to it.
pub fn center(rect: Rect, columns: i32, rows: i32) -> Rect {
    let width = columns.clamp(0, i32::from(rect.width)) as u16;
    let height = rows.clamp(0, i32::from(rect.height)) as u16;
    Rect::new(
        rect.x + (rect.width - width) / 2,
        rect.y + (rect.height - height) / 2,
        width,
        height,
    )
}

/// The rect inside `rect` by `vertical` rows at the top and bottom and `horizontal` columns at
/// either side.
pub fn inset(rect: Rect, vertical: u16, horizontal: u16) -> Rect {
    Rect::new(
        rect.x.saturating_add(horizontal),
        rect.y.saturating_add(vertical),
        rect.width.saturating_sub(horizontal.saturating_mul(2)),
        rect.height.saturating_sub(vertical.saturating_mul(2)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn spans(rects: &[Rect], dir: Dir) -> Vec<(u16, u16)> {
        rects
            .iter()
            .map(|r| match dir {
                Dir::Columns => (r.x, r.width),
                Dir::Rows => (r.y, r.height),
            })
            .collect()
    }

    fn columns(width: u16, sizes: &[i32], gap: u16) -> Vec<(u16, u16)> {
        let rects = split(Rect::new(0, 0, width, 1), Dir::Columns, sizes, gap);
        spans(&rects, Dir::Columns)
    }

    #[test]
    fn split_shares_take_rounding_last_and_match_tui() {
        assert_eq!(columns(80, &[1, -1, 1], 0), [(0, 1), (1, 78), (79, 1)]);
        assert_eq!(columns(80, &[-1, -1], 1), [(0, 39), (40, 40)]);
        // Expected values from tui's `split` under Node.
        assert_eq!(columns(10, &[-1, -1, -1], 0), [(0, 3), (3, 3), (6, 4)]);
        assert_eq!(columns(20, &[-1, 5, -1], 0), [(0, 7), (7, 5), (12, 8)]);
        assert_eq!(columns(15, &[10, 10], 0), [(0, 10), (10, 5)]);
        assert_eq!(columns(7, &[-1, -1, -1], 2), [(0, 1), (3, 1), (6, 1)]);
        assert_eq!(columns(3, &[-1, -1, -1], 2), [(0, 0), (2, 0), (4, 0)]);
        assert_eq!(columns(100, &[-1, 30], 2), [(0, 68), (70, 30)]);
        assert!(columns(10, &[], 0).is_empty());
        let shifted = split(Rect::new(3, 0, 23, 1), Dir::Columns, &[-2, -1, 5], 1);
        assert_eq!(spans(&shifted, Dir::Columns), [(3, 10), (14, 6), (21, 5)]);
    }

    #[test]
    fn split_rows_keep_the_columns() {
        let rects = split(Rect::new(1, 4, 5, 11), Dir::Rows, &[2, -1, -1], 0);
        assert_eq!(spans(&rects, Dir::Rows), [(4, 2), (6, 4), (10, 5)]);
        assert!(rects.iter().all(|r| r.x == 1 && r.width == 5));
    }

    fn along(rect: Rect, dir: Dir) -> (u16, u16) {
        match dir {
            Dir::Columns => (rect.x, rect.width),
            Dir::Rows => (rect.y, rect.height),
        }
    }

    fn across(rect: Rect, dir: Dir) -> (u16, u16) {
        along(
            rect,
            if dir == Dir::Rows {
                Dir::Columns
            } else {
                Dir::Rows
            },
        )
    }

    proptest! {
        #![proptest_config(crate::ui::arb::config(2048))]

        #[test]
        fn split_parts_stay_inside_in_order_and_shares_fill_what_is_left(
            rect in (0..300_u16, 0..300_u16, 0..260_u16, 0..260_u16)
                .prop_map(|(x, y, width, height)| Rect::new(x, y, width, height)),
            dir in prop_oneof![Just(Dir::Rows), Just(Dir::Columns)],
            sizes in prop::collection::vec(prop_oneof![-6..0_i32, 0..90_i32], 0..7),
            gap in 0..4_u16,
        ) {
            let parts = split(rect, dir, &sizes, gap);
            prop_assert_eq!(parts.len(), sizes.len());
            let (start, total) = along(rect, dir);
            let end = u32::from(start) + u32::from(total);
            let mut next = u32::from(start);
            for (part, &size) in parts.iter().zip(&sizes) {
                prop_assert_eq!(across(*part, dir), across(rect, dir));
                let (at, length) = along(*part, dir);
                if length > 0 {
                    prop_assert!(u32::from(at) >= next);
                    prop_assert!(u32::from(at) + u32::from(length) <= end);
                    next = u32::from(at) + u32::from(length);
                }
                if size >= 0 && u32::from(at) + size as u32 <= end {
                    prop_assert_eq!(i32::from(length), size);
                }
            }
            let gaps = i64::from(gap) * (sizes.len() as i64 - 1).max(0);
            let fixed: i64 = sizes.iter().filter(|&&size| size >= 0).map(|&size| i64::from(size)).sum();
            let shared = sizes.iter().any(|&size| size < 0);
            if shared && fixed + gaps <= i64::from(total) {
                let used: i64 = parts.iter().map(|part| i64::from(along(*part, dir).1)).sum();
                prop_assert_eq!(used + gaps, i64::from(total));
            }
        }

        #[test]
        fn center_and_inset_stay_inside(
            rect in (0..200_u16, 0..200_u16, 0..200_u16, 0..200_u16)
                .prop_map(|(x, y, width, height)| Rect::new(x, y, width, height)),
            columns in -10..250_i32,
            rows in -10..250_i32,
            vertical in 0..120_u16,
            horizontal in 0..120_u16,
        ) {
            let centered = center(rect, columns, rows);
            prop_assert_eq!(centered.intersection(rect), centered);
            prop_assert_eq!(i32::from(centered.width), columns.clamp(0, i32::from(rect.width)));
            let left = i32::from(centered.x - rect.x);
            let right = i32::from(rect.right() - centered.right());
            prop_assert!(right - left == 0 || right - left == 1);
            let inner = inset(rect, vertical, horizontal);
            if inner.area() > 0 {
                prop_assert_eq!(inner.intersection(rect), inner);
            }
        }
    }

    #[test]
    fn center_floors_and_clips() {
        let rect = Rect::new(2, 1, 10, 5);
        assert_eq!(center(rect, 3, 2), Rect::new(5, 2, 3, 2));
        assert_eq!(center(Rect::new(0, 0, 11, 6), 4, 3), Rect::new(3, 1, 4, 3));
        assert_eq!(center(rect, 20, 9), rect);
        assert_eq!(center(rect, -3, 1), Rect::new(7, 3, 0, 1));
    }

    #[test]
    fn inset_clamps_at_zero() {
        assert_eq!(inset(Rect::new(2, 1, 10, 5), 1, 2), Rect::new(4, 2, 6, 3));
        assert_eq!(inset(Rect::new(2, 1, 3, 1), 1, 2), Rect::new(4, 2, 0, 0));
    }
}
