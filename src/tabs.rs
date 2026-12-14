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
    /// The tab shows the wallpaper, numbered after its own boxes.
    pub wallpaper: bool,
    /// A box that runs from its row to the bottom, beside the rows below it.
    pub span: Option<&'static str>,
    /// Neighbours in a row that share one wall instead of a gap.
    pub joined: &'static [(&'static str, &'static str)],
}

pub const TABS: [TabSpec; 3] = [
    TabSpec {
        id: TabId::Overview,
        label: "Overview",
        rows: &[&["mac"], &["agents", "tokens"], &["github"]],
        drop: &["github", "tokens", "agents"],
        wallpaper: true,
        span: None,
        joined: &[],
    },
    TabSpec {
        id: TabId::System,
        label: "System",
        rows: &[&["cpu", "gpu"], &["mem", "disks", "proc"], &["net"]],
        drop: &["gpu", "disks", "net", "mem", "proc"],
        wallpaper: false,
        span: Some("proc"),
        joined: &[("mem", "disks")],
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
        wallpaper: false,
        span: None,
        joined: &[],
    },
];

/// The wallpaper's number hides and shows it like any other box.
pub const WALLPAPER_BOX: &str = "wallpaper";
pub const SESSION_BOX: &str = "session";

pub fn box_ids(tab: usize) -> Vec<&'static str> {
    let Some(spec) = TABS.get(tab) else {
        return Vec::new();
    };
    let wallpaper = spec.wallpaper.then_some(WALLPAPER_BOX);
    spec.rows
        .iter()
        .flat_map(|row| row.iter().copied())
        .chain(wallpaper)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_overview_numbers_a_wallpaper_after_its_boxes() {
        assert_eq!(
            box_ids(0),
            ["mac", "agents", "tokens", "github", "wallpaper"]
        );
        assert_eq!(box_ids(1), ["cpu", "gpu", "mem", "disks", "proc", "net"]);
        assert_eq!(
            box_ids(2),
            [
                "agents",
                "session",
                "servers",
                "worktrees",
                "limits",
                "history",
            ]
        );
        assert!(box_ids(3).is_empty());
        assert_eq!(
            TABS.map(|tab| tab.id.as_str()),
            ["overview", "system", "ai"]
        );
        assert_eq!(TABS.map(|tab| tab.label), ["Overview", "System", "Agents"]);
    }
}
