//! What the Agents tab's keys do to the picked row beyond selecting it: jump to its terminal,
//! open or copy its folder, and remove a worktree. A key only files a job; the loop runs it off
//! the main thread and its result comes back as a notice on that row.

pub mod clipboard;
pub mod jump;
pub mod run;

use crate::collectors::worktrees::Worktree;
use crate::keys::{Key, matches_shortcut};
use crate::state::{
    ARM_TIMEOUT_MS, CONFIRM_AFTER_MS, Selected, State, Use, selected_agent, selected_server,
    selected_worktree, server_selection, uses, worktree_of,
};
use crate::ui::text::printable;

/// How long a job's result stays on its row.
pub const NOTICE_MS: f64 = 5_000.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    Jump { pid: u32 },
    Open { path: String },
    Copy { path: String },
    Remove { repo_root: String, path: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub about: Selected,
    pub request: Request,
}

/// What a job said, shown on the row it was about.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub about: Selected,
    pub text: String,
    pub amber: bool,
    pub at: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RemoveFlow {
    Armed { path: String, at: f64 },
    Removing { path: String },
}

pub enum ActionKey {
    Handled {
        redraw: bool,
    },
    /// Not an action's key; whether it dropped an armed removal on the way.
    Pass {
        disarmed: bool,
    },
}

/// The picked row, as the selection names it: the first row's while nothing is selected.
pub fn picked(state: &State) -> Option<Selected> {
    if let Some(server) = selected_server(state) {
        return Some(server_selection(server));
    }
    if let Some(worktree) = selected_worktree(state) {
        return Some(Selected::Worktree {
            path: worktree.path.clone(),
        });
    }
    selected_agent(state).map(|session| Selected::Session(session.id.clone()))
}

/// The folder `f` opens and `c` copies: a session's worktree, else its own folder.
fn folder(state: &State) -> Option<String> {
    if let Some(server) = selected_server(state) {
        return Some(server.cwd.clone()).filter(|cwd| !cwd.is_empty());
    }
    if let Some(worktree) = selected_worktree(state) {
        return Some(worktree.path.clone());
    }
    let session = selected_agent(state)?;
    let path = worktree_of(state, &session.cwd).map_or(&session.cwd, |worktree| &worktree.path);
    Some(path.clone()).filter(|path| !path.is_empty())
}

fn jump_pid(state: &State) -> Option<u32> {
    if !state.jumps_to_terminals {
        return None;
    }
    let pid = match selected_server(state) {
        Some(server) => server.pid,
        None if selected_worktree(state).is_some() => return None,
        None => selected_agent(state)?.pid,
    };
    (pid != 0).then_some(pid)
}

/// Why `x` won't remove `worktree`, or `None` when it may.
fn kept_because(worktree: &Worktree, used: &[Use]) -> Option<String> {
    if worktree.locked {
        return Some("locked · unlock it with git first".to_string());
    }
    if worktree.branch.is_none() {
        return Some("detached HEAD · put its commits on a branch first".to_string());
    }
    if !used.is_empty() {
        return Some(format!("in use · stop {} first", users(used)));
    }
    match worktree.changes {
        None if !worktree.missing => {
            Some("its changes couldn't be read · remove it with git".to_string())
        }
        Some(1) => Some("1 uncommitted change · commit or stash it first".to_string()),
        Some(count) if count > 1 => Some(format!(
            "{count} uncommitted changes · commit or stash them first"
        )),
        _ => None,
    }
}

fn users(used: &[Use]) -> String {
    let mut names: Vec<String> = Vec::new();
    for found in used {
        let name = match found {
            Use::Agent { tool, .. } => tool.as_str().to_string(),
            Use::Server { port } => format!(":{port}"),
        };
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names.join(", ")
}

/// Whether `x` on the picked row is about removing its worktree: any but a main checkout.
fn on_removable(state: &State) -> bool {
    selected_worktree(state).is_some_and(|worktree| !worktree.main)
}

/// Whether the picked row offers `x remove`: a worktree that nothing keeps.
pub fn offers_remove(state: &State) -> bool {
    on_removable(state)
        && selected_worktree(state)
            .is_some_and(|worktree| kept_because(worktree, &uses(state, worktree)).is_none())
}

fn notice(state: &mut State, about: Selected, text: String, amber: bool) {
    state.agents.notice = Some(Notice {
        about,
        text,
        amber,
        at: state.now,
    });
}

fn file(state: &mut State, about: Selected, request: Request) {
    state.agents.notice = None;
    state.agents.job = Some(Job { about, request });
}

pub fn action_key(state: &mut State, key: &Key) -> ActionKey {
    let Some(about) = picked(state) else {
        return ActionKey::Pass { disarmed: false };
    };
    if matches_shortcut(key, "x") && on_removable(state) {
        return remove_key(state, about);
    }
    if matches!(state.agents.remove, Some(RemoveFlow::Armed { .. })) {
        state.agents.remove = None;
        return match matches_shortcut(key, "escape") {
            true => ActionKey::Handled { redraw: true },
            false => ActionKey::Pass { disarmed: true },
        };
    }
    let typed = |letter: &str| key.name == "char" && key.text == letter;
    if matches_shortcut(key, "enter") {
        let Some(pid) = jump_pid(state) else {
            return ActionKey::Pass { disarmed: false };
        };
        file(state, about, Request::Jump { pid });
        return ActionKey::Handled { redraw: true };
    }
    if typed("f") || typed("c") {
        let Some(path) = folder(state) else {
            return ActionKey::Handled { redraw: false };
        };
        let request = match typed("f") {
            true => Request::Open { path },
            false => Request::Copy { path },
        };
        file(state, about, request);
        return ActionKey::Handled { redraw: true };
    }
    ActionKey::Pass { disarmed: false }
}

fn remove_key(state: &mut State, about: Selected) -> ActionKey {
    let Some(worktree) = selected_worktree(state) else {
        return ActionKey::Pass { disarmed: false };
    };
    let path = worktree.path.clone();
    let repo_root = worktree.repo_root.clone();
    let busy = matches!(&state.agents.remove, Some(RemoveFlow::Removing { path: removing }) if *removing != path);
    let refused = match busy {
        true => Some("another worktree is being removed · wait for it".to_string()),
        false => kept_because(worktree, &uses(state, worktree)),
    };
    if let Some(reason) = refused {
        disarm_remove(state);
        notice(state, about, reason, true);
        return ActionKey::Handled { redraw: true };
    }
    let now = state.now;
    match state.agents.remove.clone() {
        Some(RemoveFlow::Removing { path: removing }) if removing == path => {
            ActionKey::Handled { redraw: false }
        }
        Some(RemoveFlow::Armed { path: armed, at })
            if armed == path && now - at < ARM_TIMEOUT_MS =>
        {
            if now - at < CONFIRM_AFTER_MS {
                state.agents.remove = Some(RemoveFlow::Armed { path, at: now });
                return ActionKey::Handled { redraw: false };
            }
            state.agents.remove = Some(RemoveFlow::Removing { path: path.clone() });
            file(state, about, Request::Remove { repo_root, path });
            ActionKey::Handled { redraw: true }
        }
        _ => {
            state.agents.notice = None;
            state.agents.remove = Some(RemoveFlow::Armed { path, at: now });
            ActionKey::Handled { redraw: true }
        }
    }
}

/// Drops an armed removal; whether there was one.
pub fn disarm_remove(state: &mut State) -> bool {
    let armed = matches!(state.agents.remove, Some(RemoveFlow::Armed { .. }));
    if armed {
        state.agents.remove = None;
    }
    armed
}

/// A finished job's result, on the row it was about.
pub fn record_action(state: &mut State, job: Job, result: Result<String, String>) {
    if matches!(job.request, Request::Remove { .. }) {
        state.agents.remove = None;
    }
    let (text, amber) = match result {
        Ok(text) => (text, false),
        Err(text) => (text, true),
    };
    notice(state, job.about, text, amber);
}

/// What the panel's last line says about the picked row, and whether it is amber: a removal
/// waiting on `x`, one under way, or a fresh notice.
pub fn action_line(state: &State) -> Option<(String, bool)> {
    let about = picked(state)?;
    if let Some(worktree) = selected_worktree(state) {
        match &state.agents.remove {
            Some(RemoveFlow::Armed { path, at })
                if *path == worktree.path && state.now - at < ARM_TIMEOUT_MS =>
            {
                let name = printable(&worktree.path).into_owned();
                return Some((
                    format!("remove {name} and its ignored files? x to confirm · esc to cancel"),
                    true,
                ));
            }
            Some(RemoveFlow::Removing { path }) if *path == worktree.path => {
                return Some(("removing…".to_string(), false));
            }
            _ => {}
        }
    }
    let notice = state.agents.notice.as_ref()?;
    (notice.about == about && state.now - notice.at < NOTICE_MS)
        .then(|| (notice.text.clone(), notice.amber))
}

/// The keys the picked row answers to, besides `x stop`, for the panel's key line.
pub fn row_keys(state: &State) -> Vec<(&'static str, &'static str)> {
    let mut keys = Vec::new();
    if jump_pid(state).is_some() {
        keys.push(("enter", "jump"));
    }
    if folder(state).is_some() {
        keys.push(("f", "open"));
        keys.push(("c", "copy path"));
    }
    if offers_remove(state) {
        keys.push(("x", "remove"));
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::handle_key;
    use crate::tabs::TabId;
    use crate::view::agents::fixtures::{FOUR, SIX, with_agents, with_worktrees};

    fn agents_tab() -> State {
        let mut state = with_worktrees(with_agents(SIX), FOUR);
        let sessions = &mut state.agents.snapshot.as_mut().unwrap().sessions;
        for (at, session) in sessions.iter_mut().enumerate() {
            session.pid = 4000 + at as u32;
        }
        state.tab = crate::tabs::TABS
            .iter()
            .position(|tab| tab.id == TabId::Ai)
            .unwrap();
        state
    }

    fn press(state: &mut State, shortcut: &str) -> bool {
        handle_key(state, &Key::press(shortcut))
    }

    fn pick(state: &mut State, selected: Selected) {
        state.agents.selected = Some(selected);
    }

    fn worktree(state: &State, branch: &str) -> Selected {
        let found = state
            .worktrees
            .iter()
            .find(|worktree| worktree.branch.as_deref() == Some(branch))
            .unwrap();
        Selected::Worktree {
            path: found.path.clone(),
        }
    }

    #[test]
    fn c_copies_the_worktree_a_session_runs_in() {
        let mut state = agents_tab();
        pick(&mut state, Selected::Session("claude:e5".into()));
        assert!(press(&mut state, "c"));
        assert_eq!(
            state.agents.job.map(|job| job.request),
            Some(Request::Copy {
                path: "/Users/octo/work/infra".into()
            })
        );
    }

    #[test]
    fn f_opens_a_session_folder_outside_any_worktree() {
        let mut state = agents_tab();
        pick(&mut state, Selected::Session("claude:b2".into()));
        press(&mut state, "f");
        assert_eq!(
            state.agents.job.map(|job| job.request),
            Some(Request::Open {
                path: "/Users/octo/dotfiles".into()
            })
        );
    }

    #[test]
    fn c_switches_scenes_off_the_agents_tab() {
        let mut state = with_agents(SIX);
        let scene = state.config.wallpaper.scene.clone();
        press(&mut state, "c");
        assert!(state.agents.job.is_none());
        assert_ne!(state.config.wallpaper.scene, scene);
    }

    #[test]
    fn enter_jumps_to_a_server_by_its_pid() {
        let mut state = agents_tab();
        let server = crate::state::server_order(&state)[0].clone();
        pick(&mut state, server_selection(&server));
        press(&mut state, "enter");
        assert_eq!(
            state.agents.job.map(|job| job.request),
            Some(Request::Jump { pid: server.pid })
        );
    }

    #[test]
    fn a_session_without_a_known_process_offers_no_jump() {
        let mut state = agents_tab();
        let session = crate::state::agent_order(&state)[0].id.clone();
        state
            .agents
            .snapshot
            .as_mut()
            .unwrap()
            .sessions
            .iter_mut()
            .for_each(|candidate| candidate.pid = 0);
        pick(&mut state, Selected::Session(session));
        press(&mut state, "enter");
        assert!(state.agents.job.is_none());
        assert!(!row_keys(&state).contains(&("enter", "jump")));
    }

    #[test]
    fn x_arms_then_removes_a_worktree() {
        let mut state = agents_tab();
        let chore = worktree(&state, "chore/v5");
        pick(&mut state, chore.clone());
        assert!(press(&mut state, "x"));
        assert!(state.agents.job.is_none());
        let (line, amber) = action_line(&state).unwrap();
        assert!(line.starts_with("remove ") && line.ends_with("x to confirm · esc to cancel"));
        assert!(amber);

        state.now += CONFIRM_AFTER_MS + 1.0;
        press(&mut state, "x");
        let Some(Job {
            request: Request::Remove { repo_root, path },
            about,
        }) = state.agents.job.clone()
        else {
            panic!("no removal filed: {:?}", state.agents.job);
        };
        assert_eq!(about, chore);
        assert!(path.ends_with("chore-v5"));
        assert!(repo_root.ends_with("referenta"));
        assert_eq!(action_line(&state), Some(("removing…".to_string(), false)));
    }

    #[test]
    fn a_detached_worktree_is_kept_as_its_commits_are_on_no_branch() {
        let mut state = agents_tab();
        let chore = worktree(&state, "chore/v5");
        let at = state
            .worktrees
            .iter()
            .position(|w| w.branch.as_deref() == Some("chore/v5"));
        state.worktrees[at.unwrap()].branch = None;
        pick(&mut state, chore);
        assert!(!offers_remove(&state));
        press(&mut state, "x");
        assert_eq!(state.agents.remove, None);
        assert_eq!(
            action_line(&state),
            Some((
                "detached HEAD · put its commits on a branch first".to_string(),
                true
            ))
        );
    }

    #[test]
    fn the_confirm_prompt_says_ignored_files_go_too() {
        let mut state = agents_tab();
        let chore = worktree(&state, "chore/v5");
        pick(&mut state, chore);
        press(&mut state, "x");
        let (line, _) = action_line(&state).unwrap();
        assert_eq!(
            line,
            "remove /Users/octo/.worktrees/referenta/chore-v5 and its ignored files? \
             x to confirm · esc to cancel"
        );
    }

    #[test]
    fn no_second_removal_arms_while_one_runs() {
        let mut state = agents_tab();
        let images = "/Users/octo/.worktrees/referenta/fix-images".to_string();
        let removing = Some(RemoveFlow::Removing {
            path: images.clone(),
        });
        state.agents.remove = removing.clone();
        let chore = worktree(&state, "chore/v5");
        pick(&mut state, chore);
        assert!(press(&mut state, "x"));
        assert_eq!(state.agents.remove, removing);
        assert_eq!(
            action_line(&state),
            Some((
                "another worktree is being removed · wait for it".to_string(),
                true
            ))
        );
        let infra = worktree(&state, "fix/dns");
        pick(&mut state, infra);
        press(&mut state, "x");
        assert_eq!(state.agents.remove, removing);
    }

    #[test]
    fn a_quick_second_x_does_not_confirm() {
        let mut state = agents_tab();
        let chore = worktree(&state, "chore/v5");
        pick(&mut state, chore);
        press(&mut state, "x");
        state.now += CONFIRM_AFTER_MS - 1.0;
        press(&mut state, "x");
        assert!(state.agents.job.is_none());
    }

    #[test]
    fn esc_cancels_an_armed_removal_without_opening_the_menu() {
        let mut state = agents_tab();
        let chore = worktree(&state, "chore/v5");
        pick(&mut state, chore);
        press(&mut state, "x");
        assert!(press(&mut state, "escape"));
        assert!(state.menu.is_none());
        assert_eq!(state.agents.remove, None);
    }

    #[test]
    fn a_worktree_with_changes_or_agents_is_kept() {
        let mut state = agents_tab();
        let infra = worktree(&state, "fix/dns");
        pick(&mut state, infra);
        press(&mut state, "x");
        assert_eq!(state.agents.remove, None);
        let (line, amber) = action_line(&state).unwrap();
        assert_eq!(line, "in use · stop claude first");
        assert!(amber);
    }

    #[test]
    fn a_kept_worktree_offers_no_x_but_says_why_when_pressed() {
        let mut state = agents_tab();
        let infra = worktree(&state, "fix/dns");
        pick(&mut state, infra);
        assert_eq!(row_keys(&state), [("f", "open"), ("c", "copy path")]);
        assert!(press(&mut state, "x"));
        assert!(action_line(&state).is_some());
    }

    #[test]
    fn a_worktree_whose_changes_were_not_read_is_kept() {
        let mut state = agents_tab();
        state.worktrees[2].changes = None;
        let chore = worktree(&state, "chore/v5");
        pick(&mut state, chore);
        assert!(!offers_remove(&state));
        press(&mut state, "x");
        assert_eq!(state.agents.remove, None);
    }

    #[test]
    fn uncommitted_changes_keep_a_worktree() {
        let mut state = agents_tab();
        state.agents.snapshot.as_mut().unwrap().sessions.clear();
        let infra = worktree(&state, "fix/dns");
        pick(&mut state, infra);
        press(&mut state, "x");
        assert_eq!(
            action_line(&state).map(|(line, _)| line),
            Some("4 uncommitted changes · commit or stash them first".to_string())
        );
    }

    #[test]
    fn the_main_checkout_offers_no_removal() {
        let mut state = agents_tab();
        state.worktrees[2].main = true;
        let chore = worktree(&state, "chore/v5");
        pick(&mut state, chore);
        press(&mut state, "x");
        assert_eq!(state.agents.remove, None);
        assert!(!row_keys(&state).contains(&("x", "remove")));
    }

    #[test]
    fn a_notice_shows_on_its_row_until_it_fades() {
        let mut state = agents_tab();
        pick(&mut state, Selected::Session("claude:e5".into()));
        press(&mut state, "c");
        let job = state.agents.job.take().unwrap();
        record_action(&mut state, job, Ok("copied ~/work/infra".into()));
        assert_eq!(
            action_line(&state),
            Some(("copied ~/work/infra".to_string(), false))
        );
        pick(&mut state, Selected::Session("claude:b2".into()));
        assert_eq!(action_line(&state), None);
        pick(&mut state, Selected::Session("claude:e5".into()));
        state.now += NOTICE_MS;
        assert_eq!(action_line(&state), None);
    }

    #[test]
    fn a_failed_removal_ends_the_flow_and_says_why_in_amber() {
        let mut state = agents_tab();
        let chore = worktree(&state, "chore/v5");
        pick(&mut state, chore.clone());
        state.agents.remove = Some(RemoveFlow::Removing {
            path: "/Users/octo/.worktrees/referenta/chore-v5".into(),
        });
        let job = Job {
            about: chore,
            request: Request::Remove {
                repo_root: "/r".into(),
                path: "/Users/octo/.worktrees/referenta/chore-v5".into(),
            },
        };
        record_action(&mut state, job, Err("couldn't remove it: busy".into()));
        assert_eq!(state.agents.remove, None);
        assert_eq!(
            action_line(&state),
            Some(("couldn't remove it: busy".to_string(), true))
        );
    }

    #[test]
    fn a_system_that_cannot_jump_offers_no_jump() {
        let mut state = agents_tab();
        state.jumps_to_terminals = false;
        pick(&mut state, Selected::Session("claude:e5".into()));
        assert_eq!(row_keys(&state), [("f", "open"), ("c", "copy path")]);
        press(&mut state, "enter");
        assert!(state.agents.job.is_none());
    }

    #[test]
    fn a_session_row_offers_jump_open_and_copy() {
        let mut state = agents_tab();
        pick(&mut state, Selected::Session("claude:e5".into()));
        assert_eq!(
            row_keys(&state),
            [("enter", "jump"), ("f", "open"), ("c", "copy path")]
        );
    }
}
