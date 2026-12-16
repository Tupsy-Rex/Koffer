//! Live progress and cancel/pause control for long compressions.
//!
//! Share one [`Progress`] (as `Arc<Progress>`) through [`crate::Options::progress`]
//! and read its counters from any thread while the archive is being written.
//! With `progress: None` nothing here costs anything.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What the writer is doing right now (value of [`Progress::stage`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Loading input data.
    Reading = 0,
    /// Compressing (or hashing / encrypting) the data of a file.
    Compressing = 1,
    /// Writing packed data and headers to the archive.
    Writing = 2,
    /// Writing the end-of-archive header.
    Finishing = 3,
}

/// Shared progress counters and control flags. All counters are updated with
/// relaxed atomics once per ~16-64 KB of work, never per byte.
#[derive(Debug, Default)]
pub struct Progress {
    /// Current [`Stage`] as a number (`Stage::Reading as u8`, ...).
    pub stage: AtomicU8,
    /// Input bytes loaded so far.
    pub read: AtomicU64,
    /// Input bytes compressed (or stored) so far.
    pub done: AtomicU64,
    /// Archive bytes written so far (headers included).
    pub out: AtomicU64,
    /// Set to ask the writer to stop; it then fails with [`crate::Error::Cancelled`].
    pub cancel: AtomicBool,
    /// While set, workers wait at their next block boundary.
    pub pause: AtomicBool,
    file: Mutex<String>,
}

impl Progress {
    /// A fresh, shareable progress object.
    pub fn new() -> Arc<Progress> {
        Arc::new(Progress::default())
    }

    /// Name of the entry currently being processed.
    pub fn current_file(&self) -> String {
        self.file.lock().map(|g| g.clone()).unwrap_or_default()
    }

    /// Record the entry being processed (the writer calls this once per entry).
    pub fn set_file(&self, name: &str) {
        if let Ok(mut g) = self.file.lock() {
            g.clear();
            g.push_str(name);
        }
    }

    /// The stage as an enum.
    pub fn stage(&self) -> Stage {
        match self.stage.load(Ordering::Relaxed) {
            0 => Stage::Reading,
            1 => Stage::Compressing,
            2 => Stage::Writing,
            _ => Stage::Finishing,
        }
    }

    pub(crate) fn set_stage(&self, s: Stage) {
        self.stage.store(s as u8, Ordering::Relaxed);
    }

    /// Ask the writer to stop as soon as possible.
    pub fn request_cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Pause the workers at their next block boundary.
    pub fn request_pause(&self) {
        self.pause.store(true, Ordering::Relaxed);
    }

    /// Let paused workers continue.
    pub fn resume(&self) {
        self.pause.store(false, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Called by workers at block boundaries: waits while paused and returns
    /// `false` as soon as a cancel is requested (also while paused).
    pub(crate) fn checkpoint(&self) -> bool {
        loop {
            if self.cancel.load(Ordering::Relaxed) {
                return false;
            }
            if !self.pause.load(Ordering::Relaxed) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

/// Checkpoint helper for optional progress: `true` = keep going.
#[inline]
pub(crate) fn proceed(p: Option<&Progress>) -> bool {
    p.map_or(true, Progress::checkpoint)
}

/// Add to a counter if progress tracking is on.
#[inline]
pub(crate) fn bump(p: Option<&Progress>, f: impl FnOnce(&Progress) -> &AtomicU64, n: u64) {
    if let Some(p) = p {
        f(p).fetch_add(n, Ordering::Relaxed);
    }
}
