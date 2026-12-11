//! tui's `Key` as state and menu read it; `matches_shortcut` is `terminal/keys.js`'s, copied exactly.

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

/// Where 0.1.0's `onKey` decides to quit, before the key reaches `handleKey`.
pub fn is_quit(key: &Key) -> bool {
    matches_shortcut(key, "q") || matches_shortcut(key, "ctrl+c")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uppercase_q_quits() {
        let upper = Key::character("Q");
        assert!(!upper.shift);
        assert!(matches_shortcut(&upper, "q"));
        assert!(is_quit(&upper));
        assert!(is_quit(&Key::press("q")));
        assert!(is_quit(&Key::press("ctrl+c")));
        assert!(!is_quit(&Key::press("ctrl+q")));
    }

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
}
