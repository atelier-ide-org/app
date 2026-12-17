//! The breakpoints of the project: the lines of each file the program stops at.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub struct Breakpoints {
    /// The 0-based lines of each file (simplified path), sorted.
    files: HashMap<PathBuf, Vec<usize>>,
}

impl Breakpoints {
    pub fn lines(&self, path: &Path) -> &[usize] {
        self.files.get(path).map_or(&[], Vec::as_slice)
    }

    pub fn all(&self) -> &HashMap<PathBuf, Vec<usize>> {
        &self.files
    }
}
