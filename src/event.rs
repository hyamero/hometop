//! What the input, signal and collector threads send to the main thread, over one
//! `std::sync::mpsc` channel.

use crate::actions::Job;
use crate::collectors::agents::model::AgentsSnapshot;
use crate::collectors::worktrees::Worktree;
use crate::core::types::{Limits, ToolId};
use crate::state::{Calendar, Proc, SystemSample, Temps, UsageSnapshot};

#[derive(Debug)]
pub enum Event {
    Input(crossterm::event::Event),
    /// The terminal's input can't be read any more, so nothing typed would reach the app.
    InputLost(String),
    /// A signal the signals thread caught; `terminal::action_for` says what it asks of the app.
    #[cfg(unix)]
    Signal(i32),
    System(Box<SystemSample>),
    Processes(Vec<Proc>),
    Temps(Option<Temps>),
    Limits(ToolId, Result<Limits, String>),
    /// Bytes of log read so far in the first scan, out of what it has to read.
    UsageProgress {
        done: u64,
        total: u64,
    },
    Usage(UsageSnapshot),
    UsageError(String),
    Github(Result<Calendar, String>),
    Agents(AgentsSnapshot),
    Worktrees(Vec<Worktree>),
    /// An action job finished: what it did, or why it couldn't.
    Acted {
        job: Job,
        result: Result<String, String>,
    },
}
