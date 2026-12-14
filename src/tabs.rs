#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TabId {
    Overview,
    System,
    Ai,
}

impl TabId {
    pub fn as_str(self) -> &'static str {
        match self {
            TabId::Overview => "overview",
            TabId::System => "system",
            TabId::Ai => "ai",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabSpec {
    pub id: TabId,
    pub label: &'static str,
    pub rows: &'static [&'static [&'static str]],
    /// Boxes to give up, in order, when the terminal is too small for all of them.
    pub drop: &'static [&'static str],
    /// The wallpaper fills leftover rows above this box, or at the end when it is `None` or hidden.
    pub wallpaper_before: Option<&'static str>,
}

pub const TABS: [TabSpec; 3] = [
    TabSpec {
        id: TabId::Overview,
        label: "Overview",
        rows: &[&["mac"], &["agents", "tokens"], &["github"]],
        drop: &["github", "tokens", "agents"],
        wallpaper_before: Some("github"),
    },
    TabSpec {
        id: TabId::System,
        label: "System",
        rows: &[&["cpu"], &["mem", "net"], &["disks", "proc"]],
        drop: &["disks", "net", "mem", "proc"],
        wallpaper_before: None,
    },
    TabSpec {
        id: TabId::Ai,
        label: "Agents",
        rows: &[
            &["agents", SESSION_BOX],
            &["servers", "worktrees"],
            &["limits", "history"],
        ],
        drop: &["history", "worktrees", "servers", "limits"],
        wallpaper_before: None,
    },
];

/// Numbered after a tab's own boxes, so its number hides and shows it like any other box.
pub const WALLPAPER_BOX: &str = "wallpaper";
pub const SESSION_BOX: &str = "session";

pub fn box_ids(tab: usize) -> Vec<&'static str> {
    let own = TABS.get(tab).map_or(&[][..], |spec| spec.rows);
    own.iter()
        .flat_map(|row| row.iter().copied())
        .chain([WALLPAPER_BOX])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_ids_end_with_the_wallpaper() {
        assert_eq!(
            box_ids(0),
            ["mac", "agents", "tokens", "github", "wallpaper"]
        );
        assert_eq!(
            box_ids(1),
            ["cpu", "mem", "net", "disks", "proc", "wallpaper"]
        );
        assert_eq!(
            box_ids(2),
            [
                "agents",
                "session",
                "servers",
                "worktrees",
                "limits",
                "history",
                "wallpaper"
            ]
        );
        assert_eq!(box_ids(3), ["wallpaper"]);
        assert_eq!(
            TABS.map(|tab| tab.id.as_str()),
            ["overview", "system", "ai"]
        );
        assert_eq!(TABS.map(|tab| tab.label), ["Overview", "System", "Agents"]);
        assert_eq!(TABS[0].wallpaper_before, Some("github"));
    }
}
