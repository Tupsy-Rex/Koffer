//! Context handed to every long-running operation: progress, pause/cancel, and questions to the UI.

use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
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

/// How fast a job moves bytes, measured over the last few seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rate {
    pub bytes_per_sec: f64,
    /// Seconds left at the current speed, when the total is known.
    pub eta_secs: Option<u64>,
}

/// Measures throughput from (bytes done, bytes total) samples. Shared between the worker thread
/// that feeds it and the UI that reads it.
#[derive(Default)]
pub struct Meter {
    state: Mutex<MeterState>,
}

#[derive(Default)]
struct MeterState {
    done: u64,
    total: u64,
    /// Byte total for work that reports only percentages (7-Zip): bytes = total * pct / 100.
    estimate_total: u64,
    samples: std::collections::VecDeque<(Instant, u64)>,
    /// Speed over the whole job for the graph: (seconds since the first sample, bytes per second).
    history: Vec<(f32, f32)>,
    started: Option<Instant>,
    /// Seconds between history points; doubles whenever the history is thinned out.
    step: f32,
    /// Exponential moving average of the speed (bytes/s) and the time of its last update.
    ema: Option<f64>,
    /// When the current pass began (resets with each new pass; `started` is for the whole job).
    pass_start: Option<Instant>,
    /// Bytes done at the first sample, for the whole-job average.
    first_done: u64,
    /// The time left that is shown: it counts down by itself and is only nudged towards new estimates.
    eta_shown: Option<(Instant, f64)>,
    /// Highest permille shown so far in this pass: the bar never goes back.
    permille: u32,
    /// Last time the counters moved.
    last_move: Option<Instant>,
}

/// Time constant of the speed average.
const EMA_TAU: f64 = 3.0;
/// The shown time left follows a new estimate with this time constant.
const ETA_TAU: f64 = 5.0;
/// No time left is shown before this much time and progress: it would be a guess.
const ETA_MIN_SECS: f64 = 3.0;
const ETA_MIN_PERMILLE: u32 = 20;
/// Counters that did not move for this long mean "working, no news" rather than a speed of zero.
const STALL: Duration = Duration::from_secs(2);

/// Everything the displays (window, tray, status bar, CLI) need, computed once so they agree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JobSnapshot {
    /// 0..=1000, never decreasing within a pass
    pub permille: u32,
    pub done: u64,
    pub total: u64,
    /// Smoothed speed; None while unknown or stalled
    pub bytes_per_sec: Option<f64>,
    /// Calm time left; None until it can be estimated
    pub eta_secs: Option<u64>,
    /// The counters did not move for a while although the job runs
    pub stalled: bool,
}

/// The speed history keeps at most this many points; older ones are thinned out to half.
const HISTORY_MAX: usize = 600;

/// Speed is averaged over this window: long enough to be steady, short enough to follow changes.
const WINDOW: Duration = Duration::from_secs(4);
/// A gap this long between samples means the job paused or stalled: start measuring afresh.
const GAP: Duration = Duration::from_millis(1500);
const MIN_SPAN: Duration = Duration::from_millis(500);

impl Meter {
    pub fn record(&self, done: u64, total: u64) {
        self.record_at(Instant::now(), done, total);
    }

    fn record_at(&self, now: Instant, done: u64, total: u64) {
        let mut s = self.state.lock().unwrap();
        // a new pass (7-Zip retrying with a password, or test-after-add) starts below the last value
        if done < s.done || s.samples.back().is_some_and(|&(t, _)| now.duration_since(t) > GAP) {
            s.samples.clear();
            s.ema = None;
            if done < s.done {
                s.permille = 0;
                s.eta_shown = None;
                s.first_done = done;
                s.pass_start = None;
            }
        }
        if done > s.done || s.last_move.is_none() {
            s.last_move = Some(now);
        }
        s.done = done;
        s.total = total;
        let pm = (done.min(total.max(1)) * 1000 / total.max(1)) as u32;
        s.permille = s.permille.max(pm);
        if s.samples.back().is_some_and(|&(t, _)| now.duration_since(t) < Duration::from_millis(100)) {
            return;
        }
        if let Some(&(t, d)) = s.samples.back() {
            let dt = now.duration_since(t).as_secs_f64();
            let inst = done.saturating_sub(d) as f64 / dt;
            let a = 1.0 - (-dt / EMA_TAU).exp();
            s.ema = Some(s.ema.map_or(inst, |e| e + (inst - e) * a));
        } else {
            s.first_done = done;
            s.pass_start.get_or_insert(now);
        }
        s.samples.push_back((now, done));
        while s.samples.len() > 2 && s.samples.front().is_some_and(|&(t, _)| now.duration_since(t) > WINDOW) {
            s.samples.pop_front();
        }
        let start = *s.started.get_or_insert(now);
        let t = now.duration_since(start).as_secs_f32();
        let step = if s.step > 0.0 { s.step } else { 0.5 };
        if s.history.last().is_none_or(|&(last, _)| t - last >= step) {
            let speed = rate_of(&s, now).map_or(0.0, |r| r.bytes_per_sec as f32);
            s.history.push((t, speed));
            if s.history.len() > HISTORY_MAX {
                s.history = s.history.iter().step_by(2).copied().collect();
                s.step = step * 2.0;
            }
        }
    }

    /// The speed over the job so far, oldest first: (seconds since it started, bytes per second).
    pub fn history(&self) -> Vec<(f32, f32)> {
        self.state.lock().unwrap().history.clone()
    }

    /// Seconds since the first progress of the job, if there was any.
    pub fn elapsed(&self) -> Option<f32> {
        self.state.lock().unwrap().started.map(|t| t.elapsed().as_secs_f32())
    }

    /// Sets the byte total used to turn percentages into bytes, unless one is set already.
    pub fn set_estimate_total(&self, total: u64) {
        let mut s = self.state.lock().unwrap();
        if s.estimate_total == 0 {
            s.estimate_total = total;
        }
    }

    fn record_percent(&self, pct: u32) {
        let total = self.state.lock().unwrap().estimate_total;
        if total > 0 {
            self.record(total * u64::from(pct.min(100)) / 100, total);
        }
    }

    /// Forgets the samples, e.g. while paused, so the pause does not count as slow progress.
    pub fn reset(&self) {
        let mut s = self.state.lock().unwrap();
        s.samples.clear();
        s.ema = None;
    }

    /// Speed and time left for display: smoothed speed, calm time left. Same shape as `rate`.
    pub fn smooth_rate(&self) -> Option<Rate> {
        let snap = self.snapshot();
        Some(Rate { bytes_per_sec: snap.bytes_per_sec?, eta_secs: snap.eta_secs })
    }

    pub fn snapshot(&self) -> JobSnapshot {
        self.snapshot_at(Instant::now())
    }

    fn snapshot_at(&self, now: Instant) -> JobSnapshot {
        let mut s = self.state.lock().unwrap();
        let stalled = s.last_move.is_some_and(|t| now.duration_since(t) > STALL);
        let live = s.samples.back().is_some_and(|&(t, _)| now.duration_since(t) <= GAP * 2);
        let speed = if live && !stalled && s.samples.len() >= 2 && rate_of(&s, now).is_some() { s.ema } else { None };
        let mut snap = JobSnapshot { permille: s.permille, done: s.done, total: s.total, bytes_per_sec: speed, eta_secs: None, stalled };
        let elapsed = s.pass_start.map_or(0.0, |t| now.duration_since(t).as_secs_f64());
        let left = s.total.saturating_sub(s.done) as f64;
        match (speed, s.total > s.done) {
            (Some(ema), true) if elapsed >= ETA_MIN_SECS && s.permille >= ETA_MIN_PERMILLE => {
                let overall = (s.done - s.first_done.min(s.done)) as f64 / elapsed;
                let blended = if overall > 0.0 { 0.7 * ema + 0.3 * overall } else { ema };
                let raw = left / blended;
                let shown = match s.eta_shown {
                    None => raw,
                    Some((t, prev)) => {
                        let dt = now.duration_since(t).as_secs_f64();
                        let natural = (prev - dt).max(0.0);
                        natural + (raw - natural) * (1.0 - (-dt / ETA_TAU).exp())
                    }
                };
                s.eta_shown = Some((now, shown));
                snap.eta_secs = Some(shown.ceil() as u64);
            }
            (_, false) => s.eta_shown = None,
            _ => {}
        }
        snap
    }

    pub fn rate(&self) -> Option<Rate> {
        self.rate_at(Instant::now())
    }

    fn rate_at(&self, now: Instant) -> Option<Rate> {
        rate_of(&self.state.lock().unwrap(), now)
    }
}

fn rate_of(s: &MeterState, now: Instant) -> Option<Rate> {
    let (&(t0, d0), &(t1, d1)) = (s.samples.front()?, s.samples.back()?);
    if now.duration_since(t1) > GAP * 2 {
        return None; // stalled: no honest speed to show
    }
    let span = t1.duration_since(t0);
    if span < MIN_SPAN || d1 <= d0 {
        return None;
    }
    let bytes_per_sec = (d1 - d0) as f64 / span.as_secs_f64();
    let eta_secs = (s.total > s.done).then(|| ((s.total - s.done) as f64 / bytes_per_sec).ceil() as u64);
    Some(Rate { bytes_per_sec, eta_secs })
}

type ProgressFn = Box<dyn Fn(u32, &str) + Send + Sync>;
type PasswordFn = Box<dyn Fn(&str, bool) -> Option<String> + Send + Sync>;
type ConflictFn = Box<dyn Fn(&Conflict) -> (Choice, Option<String>) + Send + Sync>;
type ConfirmFn = Box<dyn Fn(&str, &[String]) -> bool + Send + Sync>;

pub struct Ctx {
    pub cancel: Arc<AtomicBool>,
    pub paused: Arc<AtomicBool>,
    pub background: Arc<AtomicBool>,
    pub meter: Arc<Meter>,
    progress_fn: ProgressFn,
    password_fn: PasswordFn,
    conflict_fn: ConflictFn,
    confirm_fn: ConfirmFn,
    messages: Mutex<Vec<String>>,
    last: Mutex<(u32, Instant)>,
    /// Percent range the current pass of a multi-pass job maps its 0..100 onto.
    span: Mutex<(u32, u32)>,
    /// Fast path of `progress_bytes`: callers on hot read loops only touch these atomics, and the
    /// locked work runs at most every `PUBLISH_EVERY`.
    born: Instant,
    next_publish_ns: AtomicU64,
}

const PUBLISH_EVERY: Duration = Duration::from_millis(50);

impl Ctx {
    pub fn new(progress_fn: ProgressFn, password_fn: PasswordFn, conflict_fn: ConflictFn) -> Ctx {
        Ctx {
            cancel: Arc::new(AtomicBool::new(false)),
            paused: Arc::new(AtomicBool::new(false)),
            background: Arc::new(AtomicBool::new(false)),
            meter: Arc::default(),
            progress_fn,
            password_fn,
            conflict_fn,
            confirm_fn: Box::new(|_, _| true),
            messages: Mutex::new(Vec::new()),
            last: Mutex::new((u32::MAX, Instant::now())),
            span: Mutex::new((0, 100)),
            born: Instant::now(),
            next_publish_ns: AtomicU64::new(0),
        }
    }

    /// Context with no UI: never pauses, never gets a password, answers conflicts with `answer`.
    pub fn silent(answer: Choice) -> Ctx {
        Ctx::new(Box::new(|_, _| {}), Box::new(|_, _| None), Box::new(move |_| (answer, None)))
    }

    /// Uses `meter` instead of a fresh one, so the caller can read the speed from its progress callback.
    pub fn with_meter(mut self, meter: Arc<Meter>) -> Ctx {
        self.meter = meter;
        self
    }

    /// Progress of work measured in bytes: feeds the speed meter and reports the percentage.
    ///
    /// Cheap to call for every read: between publishes (50 ms) it costs one clock read and one
    /// atomic load, no locks and no allocation. The end of the work (`done >= total`) always counts.
    pub fn progress_bytes(&self, done: u64, total: u64, file: &str) {
        let now = self.born.elapsed().as_nanos() as u64;
        if done < total && now < self.next_publish_ns.load(Ordering::Relaxed) {
            return;
        }
        self.next_publish_ns.store(now + PUBLISH_EVERY.as_nanos() as u64, Ordering::Relaxed);
        self.meter.record(done, total);
        self.report((done.min(total) * 100 / total.max(1)) as u32, file);
    }

    /// Progress as a percentage only. When a byte total was set with `estimate_bytes`, the speed
    /// meter is fed from it.
    pub fn progress(&self, pct: u32, file: &str) {
        let (from, to) = *self.span.lock().unwrap();
        let pct = from + pct.min(100) * to.saturating_sub(from) / 100;
        self.meter.record_percent(pct);
        self.report(pct, file);
    }

    /// Makes the percentages of the next pass cover `from..to` of the whole job, for jobs that run
    /// a tool more than once.
    pub fn set_span(&self, from: u32, to: u32) {
        *self.span.lock().unwrap() = (from.min(100), to.clamp(from.min(100), 100));
    }

    /// The total bytes behind the percentages of the work about to run (e.g. 7-Zip), for the speed
    /// display. Ignored when a total was given already.
    pub fn estimate_bytes(&self, total: u64) {
        self.meter.set_estimate_total(total);
    }

    fn report(&self, pct: u32, file: &str) {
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
        if self.paused.load(Ordering::Relaxed) {
            while self.paused.load(Ordering::Relaxed) && !self.cancelled() {
                std::thread::sleep(Duration::from_millis(100));
            }
            self.meter.reset();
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

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;

    fn feed(m: &Meter, t0: Instant, points: &[(u64, u64)], total: u64) {
        for &(ms, done) in points {
            m.record_at(t0 + Duration::from_millis(ms), done, total);
        }
    }

    #[test]
    fn keeps_a_speed_history_for_the_graph() {
        let m = Meter::default();
        let t0 = Instant::now();
        // 10 MB/s for 5 s, a 3 s stall, then 2 MB/s
        let mut pts: Vec<(u64, u64)> = (0..=50).map(|i| (i * 100, i * MB)).collect();
        pts.extend((0..=20).map(|i| (8000 + i * 100, 50 * MB + i * MB / 5)));
        feed(&m, t0, &pts, 100 * MB);
        let h = m.history();
        assert!(h.windows(2).all(|w| w[1].0 - w[0].0 >= 0.49), "points at least half a second apart: {h:?}");
        let at = |t: f32| h.iter().find(|p| p.0 >= t).unwrap().1 as f64 / MB as f64;
        assert!((at(3.0) - 10.0).abs() < 0.5, "{h:?}");
        assert_eq!(at(8.0), 0.0, "right after the stall there is no speed yet: {h:?}");
        assert!((at(9.5) - 2.0).abs() < 0.3, "{h:?}");
        assert!(!h.iter().any(|p| p.0 > 5.1 && p.0 < 7.9), "no points during the stall: {h:?}");
        // a long job is thinned out instead of growing without end
        let long = Meter::default();
        feed(&long, t0, &(0..=4000u64).map(|i| (i * 500, i * MB)).collect::<Vec<_>>(), 5000 * MB);
        let h = long.history();
        assert!(h.len() <= HISTORY_MAX && h.len() > HISTORY_MAX / 4, "{}", h.len());
        assert!(h.last().unwrap().0 > 1900.0);
    }

    #[test]
    fn steady_speed_and_time_left() {
        let m = Meter::default();
        let t0 = Instant::now();
        // 10 MB/s for 2 s, out of 100 MB
        feed(&m, t0, &(0..=20).map(|i| (i * 100, i * MB)).collect::<Vec<_>>(), 100 * MB);
        let r = m.rate_at(t0 + Duration::from_millis(2000)).unwrap();
        assert!((r.bytes_per_sec / MB as f64 - 10.0).abs() < 0.01, "{r:?}");
        assert_eq!(r.eta_secs, Some(8));
    }

    #[test]
    fn needs_half_a_second_before_showing_a_speed() {
        let m = Meter::default();
        let t0 = Instant::now();
        feed(&m, t0, &[(0, 0), (200, MB), (400, 2 * MB)], 10 * MB);
        assert_eq!(m.rate_at(t0 + Duration::from_millis(400)), None);
    }

    #[test]
    fn follows_the_recent_speed_not_the_average() {
        let m = Meter::default();
        let t0 = Instant::now();
        // 1 MB/s for 10 s, then 20 MB/s for 5 s
        let mut pts: Vec<(u64, u64)> = (0..=100).map(|i| (i * 100, i * MB / 10)).collect();
        pts.extend((1..=50).map(|i| (10_000 + i * 100, 10 * MB + i * 2 * MB)));
        feed(&m, t0, &pts, 1000 * MB);
        let r = m.rate_at(t0 + Duration::from_millis(15_000)).unwrap();
        assert!((r.bytes_per_sec / MB as f64 - 20.0).abs() < 0.5, "{r:?}");
    }

    #[test]
    fn a_pause_does_not_count_as_slow() {
        let m = Meter::default();
        let t0 = Instant::now();
        feed(&m, t0, &(0..=10).map(|i| (i * 100, i * MB)).collect::<Vec<_>>(), 100 * MB);
        // nothing for 10 s while paused: no speed shown
        assert_eq!(m.rate_at(t0 + Duration::from_secs(11)), None);
        // after resuming, the speed comes from the new samples only
        feed(&m, t0, &(0..=10).map(|i| (11_000 + i * 100, 10 * MB + i * MB)).collect::<Vec<_>>(), 100 * MB);
        let r = m.rate_at(t0 + Duration::from_millis(12_000)).unwrap();
        assert!((r.bytes_per_sec / MB as f64 - 10.0).abs() < 0.01, "{r:?}");
    }

    #[test]
    fn percentages_become_bytes_with_an_estimated_total() {
        let ctx = Ctx::silent(Choice::Yes);
        ctx.estimate_bytes(200 * MB);
        ctx.estimate_bytes(1); // a second estimate does not replace the first
        ctx.progress(25, "a");
        let s = ctx.meter.state.lock().unwrap();
        assert_eq!((s.done, s.total), (50 * MB, 200 * MB));
    }

    #[test]
    fn a_new_pass_starts_measuring_afresh() {
        let m = Meter::default();
        let t0 = Instant::now();
        feed(&m, t0, &(0..=10).map(|i| (i * 100, i * MB)).collect::<Vec<_>>(), 10 * MB);
        feed(&m, t0, &[(1100, 0)], 10 * MB);
        assert_eq!(m.state.lock().unwrap().samples.len(), 1);
    }

    #[test]
    fn smoothed_speed_ignores_a_short_burst() {
        let m = Meter::default();
        let t0 = Instant::now();
        feed(&m, t0, &(0..=100).map(|i| (i * 100, i * MB)).collect::<Vec<_>>(), 1000 * MB);
        // a 0.3 s burst of 10x speed
        feed(&m, t0, &(1..=3).map(|i| (10_000 + i * 100, 100 * MB + i * 10 * MB)).collect::<Vec<_>>(), 1000 * MB);
        let snap = m.snapshot_at(t0 + Duration::from_millis(10_300));
        let v = snap.bytes_per_sec.unwrap() / MB as f64;
        assert!(v > 10.0 && v < 20.0, "{v}");
    }

    #[test]
    fn eta_waits_then_counts_down_calmly() {
        let m = Meter::default();
        let t0 = Instant::now();
        feed(&m, t0, &(0..=20).map(|i| (i * 100, i * MB)).collect::<Vec<_>>(), 1000 * MB);
        assert_eq!(m.snapshot_at(t0 + Duration::from_secs(2)).eta_secs, None, "too early for a guess");
        feed(&m, t0, &(21..=40).map(|i| (i * 100, i * MB)).collect::<Vec<_>>(), 1000 * MB);
        let a = m.snapshot_at(t0 + Duration::from_secs(4)).eta_secs.unwrap();
        assert!((90..=100).contains(&a), "{a}");
        // the speed halves: the shown time grows slowly, not in one jump
        feed(&m, t0, &(41..=50).map(|i| (4000 + (i - 40) * 100, 40 * MB + (i - 40) * MB / 2)).collect::<Vec<_>>(), 1000 * MB);
        let b = m.snapshot_at(t0 + Duration::from_secs(5)).eta_secs.unwrap();
        assert!(b > a - 5 && b < 2 * a, "{a} -> {b}");
    }

    #[test]
    fn the_bar_never_goes_back_but_a_new_pass_restarts() {
        let m = Meter::default();
        let t0 = Instant::now();
        feed(&m, t0, &[(0, 0), (200, 50 * MB)], 100 * MB);
        assert_eq!(m.snapshot_at(t0).permille, 500);
        // the total grew (more files found): the share would drop, the bar stays
        feed(&m, t0, &[(400, 60 * MB)], 200 * MB);
        assert_eq!(m.snapshot_at(t0).permille, 500);
        feed(&m, t0, &[(600, MB)], 100 * MB);
        assert_eq!(m.snapshot_at(t0).permille, 10);
    }

    #[test]
    fn a_stall_shows_no_speed_and_is_flagged() {
        let m = Meter::default();
        let t0 = Instant::now();
        feed(&m, t0, &(0..=20).map(|i| (i * 100, i * MB)).collect::<Vec<_>>(), 100 * MB);
        let ok = m.snapshot_at(t0 + Duration::from_millis(2100));
        assert!(ok.bytes_per_sec.is_some() && !ok.stalled);
        let st = m.snapshot_at(t0 + Duration::from_millis(5000));
        assert!(st.bytes_per_sec.is_none() && st.stalled, "{st:?}");
    }

    #[test]
    fn progress_bytes_is_throttled_but_keeps_the_end() {
        let ctx = Ctx::silent(Choice::Yes);
        for i in 0..1000u64 {
            ctx.progress_bytes(i, 2000, "a");
        }
        ctx.progress_bytes(2000, 2000, "a");
        assert_eq!(ctx.meter.state.lock().unwrap().done, 2000);
        assert!(ctx.meter.state.lock().unwrap().samples.len() <= 3);
    }
}
