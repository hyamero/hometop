//! tui's `Key` as state and menu read it; `matches_shortcut` is `terminal/keys.js`'s, copied exactly.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    /// `char` for typed text, otherwise the key's own name: `tab`, `escape`, `enter`, `up`...
    pub name: String,
    pub text: String,
    pub base: String,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl Key {
    /// A typed character with no modifiers, as a legacy terminal sends it.
    pub fn character(text: &str) -> Key {
        Key {
            name: "char".to_string(),
            text: text.to_string(),
            base: if text == " " {
                "space".to_string()
            } else {
                text.to_lowercase()
            },
            ctrl: false,
            alt: false,
            shift: false,
        }
    }

    pub fn named(name: &str) -> Key {
        Key {
            name: name.to_string(),
            text: String::new(),
            base: name.to_string(),
            ctrl: false,
            alt: false,
            shift: false,
        }
    }

    /// tui's test `press`: `"down"`, `"space"`, `"shift+tab"`, `"ctrl+d"`, `"x"`.
    pub fn press(shortcut: &str) -> Key {
        let parts: Vec<&str> = shortcut.split('+').collect();
        let name = parts.last().copied().unwrap_or("");
        let single = name == "space" || name.chars().count() == 1;
        let mut key = if single {
            Key::character(if name == "space" { " " } else { name })
        } else {
            Key::named(name)
        };
        key.ctrl = parts.contains(&"ctrl");
        key.alt = parts.contains(&"alt");
        key.shift = parts.contains(&"shift");
        key
    }
}

/// Modifiers must match exactly; a typed letter matches in either case, and the space bar is `space`.
pub fn matches_shortcut(key: &Key, shortcut: &str) -> bool {
    let lowered = shortcut.to_lowercase();
    let parts: Vec<&str> = lowered.split('+').collect();
    let name = parts.last().copied().unwrap_or("");
    let wants = |modifier: &str| parts.contains(&modifier);
    if wants("ctrl") != key.ctrl || wants("alt") != key.alt || wants("shift") != key.shift {
        return false;
    }
    if key.name != "char" {
        return key.name == name;
    }
    if key.text == " " {
        name == "space"
    } else {
        key.text.to_lowercase() == name
    }
}

/// Quit keys, checked before a key reaches `handle_key`, so no menu or mode can swallow them.
pub fn is_quit(key: &Key) -> bool {
    matches_shortcut(key, "q") || matches_shortcut(key, "ctrl+c")
}

/// A key as tui's reader hands it over, from crossterm's; `None` for what tui never delivers: a
/// release, a key with Cmd (Super, Hyper or Meta) held, a modifier or lock key alone.
pub fn from_crossterm(event: &KeyEvent) -> Option<Key> {
    let modifiers = event.modifiers;
    let system = KeyModifiers::SUPER | KeyModifiers::HYPER | KeyModifiers::META;
    if event.kind == KeyEventKind::Release || modifiers.intersects(system) {
        return None;
    }
    let mut shift = modifiers.contains(KeyModifiers::SHIFT);
    let mut key = match event.code {
        KeyCode::Char(ch) => {
            // crossterm marks a legacy uppercase letter as shifted; tui reads it as typed text.
            if ch.is_uppercase() {
                shift = false;
            }
            Key::character(ch.encode_utf8(&mut [0; 4]))
        }
        KeyCode::BackTab => {
            shift = true;
            Key::named("tab")
        }
        KeyCode::Enter if !modifiers.is_empty() => Key::named("newline"),
        KeyCode::F(number) => Key::named(&format!("f{number}")),
        code => Key::named(key_name(code)?),
    };
    key.ctrl = modifiers.contains(KeyModifiers::CONTROL);
    key.alt = modifiers.contains(KeyModifiers::ALT);
    key.shift = shift;
    Some(key)
}

fn key_name(code: KeyCode) -> Option<&'static str> {
    Some(match code {
        KeyCode::Backspace => "backspace",
        KeyCode::Enter => "enter",
        KeyCode::Left => "left",
        KeyCode::Right => "right",
        KeyCode::Up => "up",
        KeyCode::Down => "down",
        KeyCode::Home => "home",
        KeyCode::End => "end",
        KeyCode::PageUp => "pageup",
        KeyCode::PageDown => "pagedown",
        KeyCode::Tab => "tab",
        KeyCode::Delete => "delete",
        KeyCode::Insert => "insert",
        KeyCode::Esc => "escape",
        _ => return None,
    })
}

/// A paste is one key of its own, which no shortcut matches.
pub fn pasted(text: &str) -> Key {
    Key {
        text: text.to_string(),
        ..Key::named("paste")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn modifiers_must_match_exactly() {
        assert!(matches_shortcut(&Key::press("shift+tab"), "shift+tab"));
        assert!(!matches_shortcut(&Key::press("shift+tab"), "tab"));
        assert!(!matches_shortcut(&Key::press("tab"), "shift+tab"));
        assert!(!matches_shortcut(&Key::press("ctrl+m"), "m"));
    }

    #[test]
    fn space_is_named_space() {
        let space = Key::press("space");
        assert_eq!((space.name.as_str(), space.text.as_str()), ("char", " "));
        assert!(matches_shortcut(&space, "space"));
        assert!(!matches_shortcut(&Key::character("x"), "space"));
    }

    #[test]
    fn press_builds_what_tui_builds() {
        let up = Key::press("up");
        assert_eq!(
            (up.name.as_str(), up.text.as_str(), up.base.as_str()),
            ("up", "", "up")
        );
        let letter = Key::press("D");
        assert_eq!((letter.text.as_str(), letter.base.as_str()), ("D", "d"));
        let ctrl = Key::press("ctrl+d");
        assert!(ctrl.ctrl && !ctrl.shift && !ctrl.alt);
        assert_eq!((ctrl.name.as_str(), ctrl.text.as_str()), ("char", "d"));
    }

    fn crossterm(code: KeyCode, modifiers: KeyModifiers) -> Option<Key> {
        from_crossterm(&KeyEvent::new(code, modifiers))
    }

    #[test]
    fn backtab_is_shift_tab() {
        let back = crossterm(KeyCode::BackTab, KeyModifiers::SHIFT).expect("a key");
        assert_eq!(back, Key::press("shift+tab"));
        assert!(matches_shortcut(&back, "shift+tab"));
        let bare = crossterm(KeyCode::BackTab, KeyModifiers::NONE).expect("a key");
        assert_eq!(bare, Key::press("shift+tab"));
    }

    #[test]
    fn shifted_letter_text_is_kept_and_uppercase_q_quits() {
        let upper = crossterm(KeyCode::Char('Q'), KeyModifiers::SHIFT).expect("a key");
        assert_eq!(upper, Key::character("Q"));
        assert!(!upper.shift);
        assert!(matches_shortcut(&upper, "q"));
        assert!(is_quit(&upper));
        assert!(is_quit(&Key::press("q")));
        assert!(is_quit(&Key::press("ctrl+c")));
        assert!(!is_quit(&Key::press("ctrl+q")));
        let menu = crossterm(KeyCode::Char('M'), KeyModifiers::SHIFT).expect("a key");
        assert!(matches_shortcut(&menu, "m"));
        let alt = crossterm(KeyCode::Char('A'), KeyModifiers::SHIFT | KeyModifiers::ALT);
        let alt = alt.expect("a key");
        assert_eq!((alt.text.as_str(), alt.alt, alt.shift), ("A", true, false));
        let kitty = crossterm(
            KeyCode::Char('a'),
            KeyModifiers::SHIFT | KeyModifiers::CONTROL,
        );
        let kitty = kitty.expect("a key");
        assert_eq!(kitty, Key::press("ctrl+shift+a"));
        let symbol = crossterm(KeyCode::Char('?'), KeyModifiers::NONE).expect("a key");
        assert_eq!(symbol, Key::character("?"));
    }

    #[test]
    fn ctrl_letters_keep_their_text() {
        let ctrl_d = crossterm(KeyCode::Char('d'), KeyModifiers::CONTROL).expect("a key");
        assert_eq!(ctrl_d, Key::press("ctrl+d"));
        let ctrl_c = crossterm(KeyCode::Char('c'), KeyModifiers::CONTROL).expect("a key");
        assert!(is_quit(&ctrl_c));
        let ctrl_z = crossterm(KeyCode::Char('z'), KeyModifiers::CONTROL).expect("a key");
        assert!(matches_shortcut(&ctrl_z, "ctrl+z"));
        let space = crossterm(KeyCode::Char(' '), KeyModifiers::NONE).expect("a key");
        assert!(matches_shortcut(&space, "space"));
    }

    #[test]
    fn named_keys_take_tui_names() {
        let cases = [
            (KeyCode::Esc, "escape"),
            (KeyCode::Enter, "enter"),
            (KeyCode::Tab, "tab"),
            (KeyCode::Backspace, "backspace"),
            (KeyCode::Up, "up"),
            (KeyCode::Down, "down"),
            (KeyCode::Left, "left"),
            (KeyCode::Right, "right"),
            (KeyCode::Home, "home"),
            (KeyCode::End, "end"),
            (KeyCode::PageUp, "pageup"),
            (KeyCode::PageDown, "pagedown"),
            (KeyCode::Insert, "insert"),
            (KeyCode::Delete, "delete"),
            (KeyCode::F(5), "f5"),
        ];
        for (code, name) in cases {
            assert_eq!(crossterm(code, KeyModifiers::NONE), Some(Key::named(name)));
        }
        let shift_enter = crossterm(KeyCode::Enter, KeyModifiers::SHIFT).expect("a key");
        assert_eq!(
            (shift_enter.name.as_str(), shift_enter.shift),
            ("newline", true)
        );
    }

    #[test]
    fn what_tui_never_delivers_is_dropped() {
        let release = KeyEvent::new_with_kind(
            KeyCode::Char('q'),
            KeyModifiers::NONE,
            KeyEventKind::Release,
        );
        assert_eq!(from_crossterm(&release), None);
        let command = crossterm(KeyCode::Char('q'), KeyModifiers::SUPER);
        assert_eq!(command, None, "a key with Cmd held is the system's");
        assert_eq!(crossterm(KeyCode::CapsLock, KeyModifiers::NONE), None);
    }

    #[test]
    fn a_paste_matches_no_shortcut() {
        let paste = pasted("q");
        assert_eq!((paste.name.as_str(), paste.text.as_str()), ("paste", "q"));
        assert!(!is_quit(&paste));
        assert!(!matches_shortcut(&paste, "q"));
    }

    fn key_code() -> impl Strategy<Value = KeyCode> {
        prop_oneof![
            any::<char>().prop_map(KeyCode::Char),
            any::<u8>().prop_map(KeyCode::F),
            prop::sample::select(vec![
                KeyCode::Backspace,
                KeyCode::Enter,
                KeyCode::Left,
                KeyCode::Right,
                KeyCode::Up,
                KeyCode::Down,
                KeyCode::Home,
                KeyCode::End,
                KeyCode::PageUp,
                KeyCode::PageDown,
                KeyCode::Tab,
                KeyCode::BackTab,
                KeyCode::Delete,
                KeyCode::Insert,
                KeyCode::Esc,
                KeyCode::CapsLock,
                KeyCode::Null,
                KeyCode::Menu,
            ]),
        ]
    }

    fn shortcut_name() -> impl Strategy<Value = String> {
        prop_oneof![
            proptest::char::range('a', 'z').prop_map(String::from),
            proptest::char::range('0', '9').prop_map(String::from),
            prop::sample::select(vec!["up", "tab", "escape", "enter", "space", "f5"])
                .prop_map(String::from),
        ]
    }

    proptest! {
        #![proptest_config(crate::ui::arb::config(2048))]

        #[test]
        fn every_crossterm_key_reads_without_panicking_and_keeps_its_modifiers(
            code in key_code(),
            bits in any::<u8>(),
            kind in prop::sample::select(vec![KeyEventKind::Press, KeyEventKind::Repeat, KeyEventKind::Release]),
        ) {
            let modifiers = KeyModifiers::from_bits_truncate(bits);
            let event = KeyEvent::new_with_kind(code, modifiers, kind);
            let system = KeyModifiers::SUPER | KeyModifiers::HYPER | KeyModifiers::META;
            let key = from_crossterm(&event);
            if kind == KeyEventKind::Release || modifiers.intersects(system) {
                prop_assert_eq!(key, None);
                return Ok(());
            }
            if let Some(key) = key {
                prop_assert_eq!(key.ctrl, modifiers.contains(KeyModifiers::CONTROL));
                prop_assert_eq!(key.alt, modifiers.contains(KeyModifiers::ALT));
                if let KeyCode::Char(ch) = code
                    && !key.ctrl
                    && !key.alt
                    && (ch.is_uppercase() || !modifiers.contains(KeyModifiers::SHIFT))
                    && ch != '+'
                {
                    let shortcut = if ch == ' ' { "space".to_string() } else { ch.to_string() };
                    prop_assert!(matches_shortcut(&key, &shortcut), "{:?} misses {:?}", key, shortcut);
                }
            }
        }

        #[test]
        fn a_pressed_shortcut_matches_itself_and_no_other_modifiers(
            name in shortcut_name(),
            held in prop::collection::vec(any::<bool>(), 3),
            other in prop::collection::vec(any::<bool>(), 3),
        ) {
            let spell = |held: &[bool]| -> String {
                let mut parts: Vec<&str> = ["ctrl", "alt", "shift"]
                    .iter()
                    .zip(held)
                    .filter(|(_, on)| **on)
                    .map(|(name, _)| *name)
                    .collect();
                parts.push(&name);
                parts.join("+")
            };
            let key = Key::press(&spell(&held));
            prop_assert!(matches_shortcut(&key, &spell(&held)));
            prop_assert_eq!(matches_shortcut(&key, &spell(&other)), held == other);
            prop_assert_eq!(is_quit(&key), spell(&held) == "q" || spell(&held) == "ctrl+c");
        }
    }
}
