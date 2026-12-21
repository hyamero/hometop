//! Windows process table; every answer is empty until the Win32 reader lands.

use std::path::PathBuf;

use super::{Listener, LiveProcesses, ProcInfo, ProcessTable};

impl ProcessTable for LiveProcesses {
    fn list(&self) -> Vec<ProcInfo> {
        Vec::new()
    }

    fn path(&self, _pid: u32) -> Option<PathBuf> {
        None
    }

    fn args(&self, _pid: u32) -> Vec<String> {
        Vec::new()
    }

    fn cwd(&self, _pid: u32) -> Option<PathBuf> {
        None
    }

    fn open_files(&self, _pid: u32) -> Vec<PathBuf> {
        Vec::new()
    }

    fn listening(&self, _pid: u32) -> Vec<Listener> {
        Vec::new()
    }
}

pub fn tty_of(_pid: u32) -> Option<String> {
    None
}
