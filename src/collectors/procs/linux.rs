//! The System tab's process list on Linux, from `/proc`.

use std::io;

use crate::state::Proc;

#[derive(Default)]
pub struct ProcessLister;

impl ProcessLister {
    pub fn new() -> Self {
        Self
    }

    pub fn list(&mut self) -> io::Result<Vec<Proc>> {
        Ok(Vec::new())
    }
}
