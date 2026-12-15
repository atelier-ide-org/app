//! The details of a folder of the project tree: how much it holds (files, folders, bytes),
//! counted on a thread of its own, a big folder taking seconds. The count stops when the
//! details are closed.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

/// What a folder holds, everything under it included. Links are counted, not followed.
#[derive(Clone, Copy, Default)]
pub(super) struct Count {
    pub files: u64,
    pub folders: u64,
    pub bytes: u64,
    /// The whole folder was read.
    pub done: bool,
}

pub(super) struct FolderDetails {
    pub path: PathBuf,
    count: Arc<Mutex<Count>>,
    stop: Arc<AtomicBool>,
}

impl FolderDetails {
    /// Starts counting; `wake` repaints the window as the count goes on.
    pub fn start(path: &Path, wake: impl Fn() + Send + 'static) -> Self {
        let count = Arc::new(Mutex::new(Count::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (shared, stopped, root) = (count.clone(), stop.clone(), path.to_path_buf());
        std::thread::spawn(move || {
            let mut local = Count::default();
            let mut folders = vec![root];
            let mut since_shown = 0;
            while let Some(folder) = folders.pop() {
                if stopped.load(Ordering::Relaxed) {
                    return;
                }
                let Ok(entries) = fs::read_dir(&folder) else {
                    continue;
                };
                for entry in entries.flatten() {
                    // Of the entry itself: a link to a folder is not entered.
                    let Ok(kind) = entry.file_type() else {
                        continue;
                    };
                    if kind.is_dir() {
                        local.folders += 1;
                        folders.push(entry.path());
                    } else {
                        local.files += 1;
                        local.bytes += entry.metadata().map_or(0, |m| m.len());
                    }
                    since_shown += 1;
                }
                if since_shown >= 2000 {
                    since_shown = 0;
                    *shared.lock().unwrap_or_else(|e| e.into_inner()) = local;
                    wake();
                }
            }
            local.done = true;
            *shared.lock().unwrap_or_else(|e| e.into_inner()) = local;
            wake();
        });
        Self {
            path: path.to_path_buf(),
            count,
            stop,
        }
    }

    pub fn count(&self) -> Count {
        *self.count.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Drop for FolderDetails {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// `1 234 567`: a count with its thousands apart, by a narrow space that does not break.
pub(super) fn grouped(count: u64) -> String {
    let digits = count.to_string();
    let mut text = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push('\u{202F}');
        }
        text.push(digit);
    }
    text
}

/// `1,4 Go`-like: a size in the binary units Windows shows (1 KB = 1024 bytes).
pub(super) fn size_text(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}
