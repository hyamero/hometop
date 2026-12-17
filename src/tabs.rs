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
    /// Boxes numbered after the wallpaper, so the boxes the tab had before them keep their keys.
    pub numbered_last: &'static [&'static str],
    /// Boxes whose rows give way first when the screen is short; the rest give way from the bottom.
    pub yields: &'static [&'static str],
}

pub const TABS: [TabSpec; 3] = [
    TabSpec {
        id: TabId::Overview,
        label: "Overview",
        rows: &[
            &[MACHINE_BOX],
            &[AGENTS_BOX, "tokens"],
            &["proc", SERVERS_BOX],
            &["github"],
        ],
        drop: &[SERVERS_BOX, "proc", "github", "tokens", AGENTS_BOX],
        wallpaper: true,
        span: None,
        joined: &[],
        numbered_last: &["proc", SERVERS_BOX],
        yields: &[MACHINE_BOX],
    },
    TabSpec {
        id: TabId::System,
        label: "System",
        rows: &[&["cpu", "gpu"], &["mem", "disks", "proc"], &["net"]],
        drop: &["gpu", "disks", "net", "mem", "proc"],
        wallpaper: false,
        span: Some("proc"),
        joined: &[("mem", "disks")],
        numbered_last: &[],
        yields: &[],
    },
    TabSpec {
        id: TabId::Ai,
        label: "Agents",
        rows: &[
            &[AGENTS_BOX],
            &["limits", "servers", "worktrees"],
            &["history"],
        ],
        drop: &["history", "worktrees", "servers", "limits"],
        wallpaper: false,
        span: None,
        joined: &[],
        numbered_last: &[],
        yields: &[],
    },
];

/// The wallpaper's number hides and shows it like any other box.
pub const WALLPAPER_BOX: &str = "wallpaper";
pub const AGENTS_BOX: &str = "agents";
/// The machine box keeps the id `mac` in config on every OS; on screen it is named after the OS.
pub const MACHINE_BOX: &str = "mac";
/// The Overview's dev servers and worktrees, in one box.
pub const SERVERS_BOX: &str = "servers";

pub fn box_ids(tab: usize) -> Vec<&'static str> {
    let Some(spec) = TABS.get(tab) else {
        return Vec::new();
    };
    let wallpaper = spec.wallpaper.then_some(WALLPAPER_BOX);
    spec.rows
        .iter()
        .flat_map(|row| row.iter().copied())
        .filter(|id| !spec.numbered_last.contains(id))
        .chain(wallpaper)
        .chain(spec.numbered_last.iter().copied())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_overview_numbers_a_wallpaper_after_its_boxes() {
        assert_eq!(
            box_ids(0),
            [
                "mac",
                "agents",
                "tokens",
                "github",
                "wallpaper",
                "proc",
                "servers"
            ]
        );
        assert_eq!(box_ids(1), ["cpu", "gpu", "mem", "disks", "proc", "net"]);
        assert_eq!(
            box_ids(2),
            ["agents", "limits", "servers", "worktrees", "history"]
        );
        assert!(box_ids(3).is_empty());
        assert_eq!(
            TABS.map(|tab| tab.id.as_str()),
            ["overview", "system", "ai"]
        );
        assert_eq!(TABS.map(|tab| tab.label), ["Overview", "System", "Agents"]);
    }
}
