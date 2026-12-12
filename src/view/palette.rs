//! The colours and the inks the views draw with. These go through tui's style
//! tables, not packed colours, so they reach the terminal exactly as written.

use ratatui::style::Modifier;

use crate::core::color::mix;
use crate::core::format::{Tone, meter_tone};
use crate::core::types::ToolId;
use crate::ui::draw::Ink;

pub const BACKGROUND: u32 = 0x000000;
pub const PANEL: u32 = 0x0a0a0a;
pub const RAISED: u32 = 0x1f1f1f;
const TAB_ACTIVE: u32 = 0x2e2e2e;
pub const WHITE: u32 = 0xf2f2f2;
pub const TEXT: u32 = 0xd4d4d4;
pub const MUTED: u32 = 0x8f8f8f;
pub const FAINT: u32 = 0x5c5c5c;
pub const DIM: u32 = 0x4a4a4a;
pub const FADE_FLOOR: u32 = 0x3c3c3c;
pub const BORDER: u32 = 0x303030;
pub const METER_EMPTY: u32 = 0x262626;
pub const GRID_DOTS: u32 = 0x2a2a2a;
pub const BLUE: u32 = 0x7aa2f7;
pub const TEAL: u32 = 0x5fc4b5;
pub const GREEN: u32 = 0x6cbf84;
pub const AMBER: u32 = 0xe5c07b;
pub const RED: u32 = 0xef7b7b;
pub const PURPLE: u32 = 0xa98bf0;
pub const PINK: u32 = 0xe49ac0;
pub const CLAY: u32 = 0xd9825b;
pub const HOTKEY: u32 = GREEN;

pub const CONTRIBUTION_GREENS: [u32; 5] = [0x1c1f1d, 0x1f4a2c, 0x2c6b3d, 0x45925a, 0x6cbf84];

pub fn tint(accent: u32) -> u32 {
    mix(accent, BACKGROUND, 0.72)
}

pub fn fade(share: f64, top: u32) -> u32 {
    mix(top, FADE_FLOOR, share.clamp(0.0, 1.0))
}

const HEAT_BEND: f64 = 0.65;

pub fn heat(share: f64) -> u32 {
    if share < HEAT_BEND {
        mix(GREEN, AMBER, share / HEAT_BEND)
    } else {
        mix(AMBER, RED, (share - HEAT_BEND) / (1.0 - HEAT_BEND))
    }
}

pub fn alert_or(used_percent: f64, calm: u32) -> u32 {
    match meter_tone(used_percent) {
        Tone::Danger => RED,
        Tone::Warn => AMBER,
        Tone::Ok => calm,
    }
}

pub fn tool_color(tool: ToolId) -> u32 {
    match tool {
        ToolId::Claude => CLAY,
        ToolId::Codex => BLUE,
        ToolId::Opencode => TEAL,
        ToolId::Gemini => PURPLE,
        ToolId::Copilot => PINK,
    }
}

pub fn tone_color(tone: Tone) -> u32 {
    match tone {
        Tone::Ok => GREEN,
        Tone::Warn => AMBER,
        Tone::Danger => RED,
    }
}

pub const fn ink(fg: u32, bg: u32, bold: bool, strikethrough: bool) -> Ink {
    let bold = if bold {
        Modifier::BOLD
    } else {
        Modifier::empty()
    };
    let struck = if strikethrough {
        Modifier::CROSSED_OUT
    } else {
        Modifier::empty()
    };
    Ink {
        fg: Some(fg),
        bg: Some(bg),
        modifier: bold.union(struck),
    }
}

const fn plain(fg: u32, bg: u32) -> Ink {
    ink(fg, bg, false, false)
}

const fn bold(fg: u32, bg: u32) -> Ink {
    ink(fg, bg, true, false)
}

pub const fn color_ink(color: u32) -> Ink {
    plain(color, PANEL)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inks {
    pub plain: Ink,
    pub bold: Ink,
    pub muted: Ink,
    pub faint: Ink,
    pub border: Ink,
    pub green: Ink,
    pub amber: Ink,
    pub red: Ink,
    pub blue: Ink,
    pub teal: Ink,
    pub track: Ink,
    pub tab: Ink,
    pub tab_active: Ink,
    pub tab_underline: Ink,
    pub tab_hotkey: Ink,
    pub tab_active_hotkey: Ink,
    pub hotkey: Ink,
    pub menu_border: Ink,
    pub selected: Ink,
    pub selected_hotkey: Ink,
    pub hint_key: Ink,
    pub hint_text: Ink,
    pub hint_dim: Ink,
    pub hint_struck: Ink,
    pub title: Ink,
    pub clock: Ink,
    pub screen: Ink,
    pub tip_text: Ink,
    pub tip_bold: Ink,
    pub tip_muted: Ink,
    pub tip_border: Ink,
}

const INKS: Inks = Inks {
    plain: plain(TEXT, PANEL),
    bold: bold(WHITE, PANEL),
    muted: plain(MUTED, PANEL),
    faint: plain(FAINT, PANEL),
    border: plain(BORDER, PANEL),
    green: plain(GREEN, PANEL),
    amber: plain(AMBER, PANEL),
    red: plain(RED, PANEL),
    blue: plain(BLUE, PANEL),
    teal: plain(TEAL, PANEL),
    track: plain(METER_EMPTY, PANEL),
    tab: plain(MUTED, BACKGROUND),
    tab_active: bold(WHITE, TAB_ACTIVE),
    tab_underline: plain(HOTKEY, BACKGROUND),
    tab_hotkey: bold(HOTKEY, BACKGROUND),
    tab_active_hotkey: bold(HOTKEY, TAB_ACTIVE),
    hotkey: bold(HOTKEY, PANEL),
    menu_border: plain(HOTKEY, PANEL),
    selected: bold(WHITE, RAISED),
    selected_hotkey: bold(HOTKEY, RAISED),
    hint_key: bold(HOTKEY, BACKGROUND),
    hint_text: plain(MUTED, BACKGROUND),
    hint_dim: plain(FAINT, BACKGROUND),
    hint_struck: ink(FAINT, BACKGROUND, false, true),
    title: bold(WHITE, BACKGROUND),
    clock: plain(MUTED, BACKGROUND),
    screen: plain(TEXT, BACKGROUND),
    tip_text: plain(TEXT, RAISED),
    tip_bold: bold(WHITE, RAISED),
    tip_muted: plain(MUTED, RAISED),
    tip_border: plain(0x3d3d3d, RAISED),
};

pub fn inks() -> &'static Inks {
    &INKS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_matches_the_restyle() {
        assert_eq!(
            (WHITE, TEXT, MUTED, FAINT),
            (0xf2f2f2, 0xd4d4d4, 0x8f8f8f, 0x5c5c5c)
        );
        assert_eq!(
            (DIM, FADE_FLOOR, BORDER, METER_EMPTY, GRID_DOTS),
            (0x4a4a4a, 0x3c3c3c, 0x303030, 0x262626, 0x2a2a2a)
        );
        assert_eq!(
            (GREEN, AMBER, RED, BLUE, TEAL, PURPLE, PINK, CLAY),
            (
                0x6cbf84, 0xe5c07b, 0xef7b7b, 0x7aa2f7, 0x5fc4b5, 0xa98bf0, 0xe49ac0, 0xd9825b
            )
        );
        assert_eq!(HOTKEY, GREEN);
        assert_eq!(
            CONTRIBUTION_GREENS,
            [0x1c1f1d, 0x1f4a2c, 0x2c6b3d, 0x45925a, 0x6cbf84]
        );
        assert_eq!(tool_color(ToolId::Claude), CLAY);
    }

    #[test]
    fn tints_match_the_restyle_table() {
        assert_eq!(tint(GREEN), 0x1e3525);
        assert_eq!(tint(BLUE), 0x222d45);
        assert_eq!(tint(AMBER), 0x403622);
        assert_eq!(tint(PINK), 0x402b36);
    }

    #[test]
    fn fade_runs_from_the_colour_to_the_floor() {
        assert_eq!(fade(0.0, WHITE), WHITE);
        assert_eq!(fade(1.0, WHITE), FADE_FLOOR);
        assert_eq!(fade(0.5, WHITE), mix(WHITE, FADE_FLOOR, 0.5));
        assert_eq!(fade(7.0, TEXT), FADE_FLOOR);
    }

    #[test]
    fn heat_bends_at_two_thirds() {
        assert_eq!(heat(0.0), GREEN);
        assert_eq!(heat(0.65), AMBER);
        assert_eq!(heat(1.0), RED);
        assert_eq!(heat(0.325), mix(GREEN, AMBER, 0.5));
    }

    #[test]
    fn only_warn_and_danger_get_colour() {
        assert_eq!(alert_or(10.0, TEXT), TEXT);
        assert_eq!(alert_or(75.0, TEXT), AMBER);
        assert_eq!(alert_or(95.0, TEXT), RED);
    }
}
