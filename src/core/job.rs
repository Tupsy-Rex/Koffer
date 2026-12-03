//! Context handed to every long-running operation: progress, pause/cancel, and questions to the UI.

use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Yes,
    YesAll,
    No,
    NoAll,
    Rename,
    Cancel,
}

impl Choice {
    pub fn parse(s: &str) -> Choice {
        match s {
            "yes" => Choice::Yes,
            "yesall" => Choice::YesAll,
            "no" => Choice::No,
            "noall" => Choice::NoAll,
            "rename" => Choice::Rename,
            _ => Choice::Cancel,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Conflict {
    pub path: String,
    pub name: String,
    #[serde(rename = "existingSize")]
    pub existing_size: String,
    #[serde(rename = "existingTime")]
    pub existing_time: String,
    #[serde(rename = "newSize")]
    pub new_size: String,
    #[serde(rename = "newTime")]
    pub new_time: String,
}

#[derive(Debug)]
pub enum OpError {
    NeedPassword,
    Cancelled,
    Failed(String),
}

impl std::fmt::Display for OpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpError::NeedPassword => write!(f, "A password is required"),
            OpError::Cancelled => write!(f, "Operation cancelled"),
            OpError::Failed(s) => write!(f, "{s}"),
        }
    }
}

impl From<std::io::Error> for OpError {
    fn from(e: std::io::Error) -> Self {
        OpError::Failed(e.to_string())
    }
}

pub type OpResult<T> = Result<T, OpError>;

type ProgressFn = Box<dyn Fn(u32, &str) + Send + Sync>;
type PasswordFn = Box<dyn Fn(&str, bool) -> Option<String> + Send + Sync>;
type ConflictFn = Box<dyn Fn(&Conflict) -> (Choice, Option<String>) + Send + Sync>;
type ConfirmFn = Box<dyn Fn(&str, &[String]) -> bool + Send + Sync>;

pub struct Ctx {
    pub cancel: Arc<AtomicBool>,
    pub paused: Arc<AtomicBool>,
    pub background: Arc<AtomicBool>,
    progress_fn: ProgressFn,
    password_fn: PasswordFn,
    conflict_fn: ConflictFn,
    confirm_fn: ConfirmFn,
    messages: Mutex<Vec<String>>,
    last: Mutex<(u32, Instant)>,
}

impl Ctx {
    pub fn new(progress_fn: ProgressFn, password_fn: PasswordFn, conflict_fn: ConflictFn) -> Ctx {
        Ctx {
            cancel: Arc::new(AtomicBool::new(false)),
            paused: Arc::new(AtomicBool::new(false)),
            background: Arc::new(AtomicBool::new(false)),
            progress_fn,
            password_fn,
            conflict_fn,
            confirm_fn: Box::new(|_, _| true),
            messages: Mutex::new(Vec::new()),
            last: Mutex::new((u32::MAX, Instant::now())),
        }
    }

    /// Context with no UI: never pauses, never gets a password, answers conflicts with `answer`.
    pub fn silent(answer: Choice) -> Ctx {
        Ctx::new(Box::new(|_, _| {}), Box::new(|_, _| None), Box::new(move |_| (answer, None)))
    }

    pub fn progress(&self, pct: u32, file: &str) {
        let pct = pct.min(100);
        let mut last = self.last.lock().unwrap();
        if pct != last.0 || last.1.elapsed() > Duration::from_millis(80) {
            *last = (pct, Instant::now());
            drop(last);
            (self.progress_fn)(pct, file);
        }
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Blocks while paused. Errors if the job was cancelled.
    pub fn checkpoint(&self) -> OpResult<()> {
        while self.paused.load(Ordering::Relaxed) && !self.cancelled() {
            std::thread::sleep(Duration::from_millis(100));
        }
        if self.cancelled() {
            Err(OpError::Cancelled)
        } else {
            Ok(())
        }
    }

    pub fn ask_password(&self, archive_name: &str, wrong: bool) -> Option<String> {
        (self.password_fn)(archive_name, wrong)
    }

    pub fn ask_conflict(&self, c: &Conflict) -> (Choice, Option<String>) {
        (self.conflict_fn)(c)
    }

    /// Replaces the yes/no question used for safety warnings (default: always proceed).
    pub fn with_confirm(mut self, f: ConfirmFn) -> Ctx {
        self.confirm_fn = f;
        self
    }

    pub fn confirm(&self, title: &str, lines: &[String]) -> bool {
        (self.confirm_fn)(title, lines)
    }

    pub fn msg(&self, s: impl Into<String>) {
        let s = s.into();
        let mut m = self.messages.lock().unwrap();
        if m.len() < 5000 && !m.contains(&s) {
            m.push(s);
        }
    }

    pub fn messages(&self) -> Vec<String> {
        self.messages.lock().unwrap().clone()
    }
}
