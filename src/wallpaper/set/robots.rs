//! Robot works: plain robots build a girder frame on the red planet. A hauler carries crates from
//! a dig pile to the welder, the welder throws sparks, and a small digger works the plain; by day a
//! drone ferries a girder over a domed base and a row of solar panels.

use super::*;
use crate::core::jsmath::hypot;

/// The canvas row the robots stand on.
const GROUND: f64 = 16.0;

/// A sprite's colours by letter: heads, bodies, eyes, lamps, arms, legs, chest lights, girders,
/// crates, the dig pile, the welder's visor and the digger's tracks.
fn ink(ch: u8, night: bool) -> &'static str {
    let (day, dark) = match ch {
        b'h' => ("#f2f0ea", "#8a8a92"),
        b'H' => ("#c8c4bc", "#5a5a62"),
        b'b' => ("#e4e0d8", "#7a7a82"),
        b'B' => ("#a8a49c", "#4a4a52"),
        b'e' => ("#2ab8ff", "#7ae8ff"),
        b'r' => ("#ff4a3a", "#ff5a4a"),
        b'a' => ("#7a7670", "#3a3a40"),
        b'l' => ("#4a4640", "#26262a"),
        b'c' => ("#ffb020", "#ffc040"),
        b'g' => ("#5a5450", "#2e2624"),
        b'x' => ("#c8964e", "#5a4028"),
        b'X' => ("#8a6030", "#3a2818"),
        b'p' => ("#8e4a2c", "#2a1610"),
        b'q' => ("#a85e3a", "#321a12"),
        b'v' => ("#2a2c34", "#7ae8ff"),
        _ => ("#3a3432", "#161212"),
    };
    if night { dark } else { day }
}

const FRAME: [&str; 8] = [
    "g...g...g",
    "ggggggggg",
    "g.xxg...g",
    "gxxXg...g",
    "ggggggggg",
    "gxXgxx.xg",
    "gxxgxX.xg",
    "ggggggggg",
];

const PILE: [&str; 4] = ["....qq....", "..qqpqqx..", ".qpqqqpxX.", "qqpqqqqqpq"];

/// Faces right; flipped to face left. Its legs take turns below it.
const HAULER: [&str; 10] = [
    "....r....",
    "....a....",
    "..hhhhh..",
    "..hehe H.",
    "..hhhhH..",
    "...aaa...",
    ".bbbbbbB.",
    "abbcbbbBa",
    "a.bbbbB.a",
    "..bb.bB..",
];
const HAULER_LEGS: [&str; 2] = ["..l...l..", "...l.l..."];

const CRATE: [&str; 3] = ["xxx", "xXx", "xxX"];

/// Faces left, arm out to the frame, visor down.
const WELDER: [&str; 10] = [
    "..hhhhh.", "..vvvvh.", "..hhhhH.", "...aaa..", ".bbbbbbB", "aabbcbbB", "..bbbbbB", "..bbbbbB",
    "..bb.bB.", "..l...l.",
];

const DIGGER: [&str; 6] = ["..hhh.", "..heh.", ".bbbbB", "abbcbB", "a.ttt.", "tttttt"];

const DRONE: [&str; 4] = ["aa.aa", ".hhh.", "..g..", "ggggg"];
/// The drone flies in from past the right edge to the site and back out again, so it never
/// jumps: the column it turns at, and how far it flies each way.
const DRONE_SITE: f64 = 46.0;
const DRONE_REACH: f64 = 46.0;

/// The far base's domes: centre and radius.
const DOMES: [[f64; 2]; 3] = [[8.0, 2.2], [13.0, 1.6], [16.5, 1.2]];

const SOLAR_FROM: f64 = 27.0;
const SOLAR_TO: f64 = 41.0;
const SOLAR_ROW: f64 = 14.0;

/// The letter of `rows` drawn with its top left at (`x0`, `y0`) that covers the cell, if any.
fn sprite(rows: &[&str], x0: f64, y0: f64, flip: bool, at: Sample) -> Option<u8> {
    let [fx, fy] = at.snap;
    let (i, j) = (fx - x0, fy - y0);
    let width = rows[0].len();
    if j < 0.0 || j >= rows.len() as f64 || i < 0.0 || i >= width as f64 {
        return None;
    }
    let i = i as usize;
    let ch = rows[j as usize].as_bytes()[if flip { width - 1 - i } else { i }];
    (ch != b'.' && ch != b' ').then_some(ch)
}

/// What the work site puts on a cell: a colour, or a glow or haze to lay over the ground.
enum Site {
    Ink(&'static str),
    Glow,
    Haze,
}

fn site(at: Sample, night: bool, t: f64) -> Option<Site> {
    let [fx, fy] = at.snap;
    let inked = |ch: Option<u8>| ch.map(|ch| Site::Ink(ink(ch, night)));
    let leg = (t * 0.1) % 2.0;
    let to_frame = leg < 1.0;
    let along = if to_frame { leg } else { 2.0 - leg };
    let hx = js_round(74.0 - along * 11.0);
    let mut body = [""; 11];
    body[..10].copy_from_slice(&HAULER);
    body[10] = HAULER_LEGS[((t * 4.0).floor() % 2.0) as usize];
    let found = sprite(&body, hx, GROUND - body.len() as f64, to_frame, at)
        .or_else(|| {
            to_frame
                .then(|| sprite(&CRATE, hx - 3.0, GROUND - 5.0, false, at))
                .flatten()
        })
        .or_else(|| sprite(&PILE, 77.0, GROUND - PILE.len() as f64, false, at))
        .or_else(|| sprite(&WELDER, 55.0, GROUND - WELDER.len() as f64, false, at))
        .or_else(|| sprite(&FRAME, 46.0, GROUND - FRAME.len() as f64, false, at));
    if found.is_some() {
        return inked(found);
    }
    let bob = (t * 3.0).floor() % 2.0;
    let digger = sprite(&DIGGER, 18.0, GROUND - DIGGER.len() as f64 + bob, false, at);
    if digger.is_some() {
        return inked(digger);
    }
    if fx == 17.0 && fy == GROUND - 2.0 + bob {
        return inked(Some(b'a'));
    }
    let flick = at.speck((t * 8.0).floor());
    if hypot(fx - 54.5, (fy - 10.5) * 1.3) < 3.2 && flick < 0.3 {
        let bright = flick < 0.15;
        return Some(Site::Ink(match (night, bright) {
            (true, true) => "#fff6d0",
            (true, false) => "#ffb040",
            (false, true) => "#fffbe8",
            (false, false) => "#ffa030",
        }));
    }
    let puff = hypot((fx - 15.5) / 2.4, fy - 13.0 + (t * 2.0) % 1.5);
    if puff < 1.0 && at.speck((t * 3.0).floor() + 40.0) < 0.5 {
        return Some(Site::Ink(if night { "#3a2820" } else { "#d8a07a" }));
    }
    if night && fy >= GROUND && hypot((fx - 56.0) / 9.0, fy - GROUND) < 1.2 {
        return Some(Site::Glow);
    }
    let near_weld = fx > 44.0 && fx < 70.0 && hypot((fx - 55.0) / 12.0, (fy - 11.0) / 6.0) < 1.0;
    if night && fy < GROUND && near_weld {
        return Some(Site::Haze);
    }
    None
}

/// The morning's set dressing: a drone bringing a girder in and flying back out empty, a domed base on the far ridge and a row
/// of solar panels catching the low sun.
fn morning(at: Sample, ground: Rgb, t: f64) -> Option<Rgb> {
    let [fx, fy] = at.snap;
    let trip = (t * 1.6 / (2.0 * DRONE_REACH)) % 1.0;
    let dx = DRONE_SITE + DRONE_REACH * (2.0 * trip - 1.0).abs();
    let (i, j) = (js_round(fx - dx), js_round(fy));
    let rows = if trip < 0.5 { 4.0 } else { 3.0 };
    if (0.0..rows).contains(&j) && (0.0..5.0).contains(&i) {
        let ch = DRONE[j as usize].as_bytes()[i as usize];
        let col = match ch {
            b'a' if (t * 12.0).floor() % 2.0 != 0.0 => Some("#e8e4dc"),
            b'a' => Some("#7a7670"),
            b'h' => Some("#f2f0ea"),
            b'g' => Some("#5a5450"),
            _ => None,
        };
        if let Some(col) = col {
            return Some(hex(col));
        }
    }
    if fy == 1.0 && fx == js_round(dx) + 4.0 {
        return Some(hex("#2ab8ff"));
    }
    let top = 12.6;
    for [cx, r] in DOMES {
        if fy < top + 0.5 && hypot(fx + 0.5 - cx, (fy + 0.5 - top) * 1.5) < r {
            let side = if fx + 0.5 < cx { "#f4e4d4" } else { "#c8a890" };
            return Some(mix(ground, side, 0.75));
        }
    }
    if fy == 11.0 && fx == 13.0 && t % 2.0 < 0.5 {
        return Some(hex("#ff5a4a"));
    }
    let on_panels = (SOLAR_ROW..=SOLAR_ROW + 1.0).contains(&fy)
        && (SOLAR_FROM..=SOLAR_TO).contains(&fx)
        && (fx - SOLAR_FROM) % 4.0 != 3.0;
    if on_panels {
        if fy == SOLAR_ROW {
            let glint = (fx + t.floor()) % 7.0 == 0.0;
            return Some(hex(if glint { "#c8e4ff" } else { "#3a5a8a" }));
        }
        return Some(hex("#5a5450"));
    }
    None
}

pub(super) fn pixel(at: Sample, night: bool, t: f64) -> Rgb {
    let mut ground = red::land(at, night, t);
    if !night && let Some(c) = morning(at, ground, t) {
        return c;
    }
    let site = site(at, night, t);
    let [fx, fy] = at.cell;
    if !night && fy < 9.0 && site.is_none() {
        let wisp = noise(fx * 0.06 - t * 0.02, fy * 0.5, 130.0);
        if wisp > 0.6 {
            ground = mix(ground, "#f6dcc8", (wisp - 0.6) * 1.1);
        }
    }
    match site {
        Some(Site::Ink(c)) => hex(c),
        Some(Site::Glow) => mix(ground, "#ffb040", 0.3),
        Some(Site::Haze) => mix(ground, "#ff9a40", 0.12),
        None => ground,
    }
}
