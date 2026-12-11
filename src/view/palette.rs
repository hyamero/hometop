//! 0.1.0's colours and the inks the views draw with (`palette.ts`). These go through tui's style
//! tables, not packed colours, so they reach the terminal exactly as written.

use ratatui::style::Modifier;

use crate::core::format::Tone;
use crate::core::types::ToolId;
use crate::ui::draw::Ink;

pub const BACKGROUND: u32 = 0x000000;
pub const PANEL: u32 = 0x0a0a0a;
pub const RAISED: u32 = 0x1f1f1f;
const TAB_ACTIVE: u32 = 0x2e2e2e;
pub const WHITE: u32 = 0xffffff;
pub const TEXT: u32 = 0xededed;
pub const MUTED: u32 = 0xa1a1a1;
pub const FAINT: u32 = 0x6e6e6e;
pub const BLUE: u32 = 0x52a8ff;
pub const TEAL: u32 = 0x0ac7b4;
pub const GREEN: u32 = 0x62c073;
pub const AMBER: u32 = 0xffb224;
pub const RED: u32 = 0xff6166;
pub const PURPLE: u32 = 0xbf7af0;
pub const PINK: u32 = 0xf75f8f;
pub const HOTKEY: u32 = 0x39d353;

pub const CONTRIBUTION_GREENS: [u32; 5] = [0x161b22, 0x0e4429, 0x006d32, 0x26a641, 0x39d353];

pub fn tool_color(tool: ToolId) -> u32 {
    match tool {
        ToolId::Claude => AMBER,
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
    border: plain(0x2c2c2c, PANEL),
    green: plain(GREEN, PANEL),
    amber: plain(AMBER, PANEL),
    red: plain(RED, PANEL),
    blue: plain(BLUE, PANEL),
    teal: plain(TEAL, PANEL),
    track: plain(0x2e2e2e, PANEL),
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
