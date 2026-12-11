//! What the collector threads send to the main thread, over one `std::sync::mpsc` channel.

use crate::state::UsageSnapshot;

#[derive(Debug)]
pub enum Event {
    /// Bytes of log read so far in the first scan, out of what it has to read.
    UsageProgress {
        done: u64,
        total: u64,
    },
    Usage(UsageSnapshot),
    UsageError(String),
}
