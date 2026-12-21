//! Windows exposes no temperature sensors to read yet.

use crate::state::Temps;

pub struct TempsReader;

impl TempsReader {
    pub fn new() -> Option<Self> {
        None
    }

    pub fn read(&mut self) -> Option<Temps> {
        None
    }
}
