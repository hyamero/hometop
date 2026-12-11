//! What the input, signal and collector threads send to the main thread, over one
//! `std::sync::mpsc` channel.

use crate::core::types::{Limits, ToolId};
use crate::state::{Calendar, Proc, SystemSample, Temps, UsageSnapshot};

#[derive(Debug)]
pub enum Event {
    Input(crossterm::event::Event),
    /// SIGTERM, SIGHUP, SIGINT or SIGQUIT: the terminal is put back and the app exits.
    Signal(i32),
    System(SystemSample),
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
}
