//! Driver for the 7-Zip (and RAR) command line tools: progress parsing, pause/cancel, listing.

use super::entry::{Entry, Props};
use super::job::{Ctx, OpError, OpResult};
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub struct Run {
    pub code: i32,
    pub password_problem: bool,
    pub errors: Vec<String>,
    pub text: String,
}

impl Run {
    /// 7-Zip: 0 ok, 1 warning (non fatal). RAR: 0 ok, 1 warning.
    pub fn ok(&self) -> bool {
        self.code == 0 || self.code == 1
    }
    pub fn error_text(&self, fallback: &str) -> String {
        if self.errors.is_empty() {
            format!("{fallback} (exit code {})", self.code)
        } else {
            self.errors.join("\n")
        }
    }
}

fn is_error_line(s: &str) -> bool {
    const KEYS: &[&str] = &[
        "ERROR", "Error", "WARNING", "Wrong password", "Can not", "Cannot", "CRC Failed", "Data Error",
        "Unexpected end", "Headers Error", "Unsupported", "is not archive", "corrupt", "Corrupt", "incorrect password",
        "Checksum error", "No such file", "Access denied", "Permission denied", "is not RAR archive",
    ];
    KEYS.iter().any(|k| s.contains(k))
}

fn is_password_problem(s: &str) -> bool {
    s.contains("Wrong password") || s.contains("Enter password") || s.contains("incorrect password")
        || s.contains("password is incorrect") || s.contains("Incorrect password")
}

/// Parses "  45% 12 - dir/file.txt" -> (45, "dir/file.txt")
/// par2/rar style "Processing: 12.3%" (no file name).
fn parse_labelled_percent(t: &str) -> Option<(u32, String)> {
    let body = t.trim_end().strip_suffix('%')?;
    let (label, num) = body.rsplit_once(':')?;
    if label.trim().is_empty() || !label.trim().chars().all(|c| c.is_alphabetic() || c == ' ') {
        return None;
    }
    let v: f32 = num.trim().parse().ok()?;
    Some((v.clamp(0.0, 100.0) as u32, String::new()))
}

fn parse_progress(s: &str) -> Option<(u32, String)> {
    let t = s.trim_start();
    let digits: String = t.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() || !t[digits.len()..].starts_with('%') {
        return parse_labelled_percent(t);
    }
    let pct: u32 = digits.parse().ok()?;
    let mut rest = t[digits.len() + 1..].trim_start();
    let n = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    rest = rest[n..].trim_start();
    let mut chars = rest.chars();
    if let (Some(op), Some(' ')) = (chars.next(), chars.next()) {
        if "+-.UR=TD".contains(op) {
            rest = &rest[2..];
        }
    }
    Some((pct, rest.trim().to_string()))
}

pub fn run(ctx: &Ctx, exe: &Path, args: &[String], cwd: Option<&Path>) -> OpResult<Run> {
    ctx.checkpoint()?;
    // an archive held in memory (opened inside another one) has to be a real file for the tool
    for a in args {
        super::memarc::materialize(Path::new(a))?;
    }
    let mut cmd = Command::new(exe);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(c) = cwd {
        cmd.current_dir(c);
    }
    let mut child = cmd.spawn().map_err(|e| OpError::Failed(format!("Cannot start {}: {e}", exe.display())))?;
    let pid = child.id() as libc::pid_t;

    // Monitor: forwards pause/background/cancel to the child process.
    let done = Arc::new(AtomicBool::new(false));
    let monitor = {
        let (done, cancel, paused, bg) = (done.clone(), ctx.cancel.clone(), ctx.paused.clone(), ctx.background.clone());
        std::thread::spawn(move || {
            let (mut was_paused, mut was_bg) = (false, false);
            while !done.load(Ordering::Relaxed) {
                if cancel.load(Ordering::Relaxed) {
                    unsafe {
                        libc::kill(pid, libc::SIGCONT);
                        libc::kill(pid, libc::SIGTERM);
                    }
                    std::thread::sleep(Duration::from_millis(400));
                    if !done.load(Ordering::Relaxed) {
                        unsafe { libc::kill(pid, libc::SIGKILL) };
                    }
                    break;
                }
                let p = paused.load(Ordering::Relaxed);
                if p != was_paused {
                    unsafe { libc::kill(pid, if p { libc::SIGSTOP } else { libc::SIGCONT }) };
                    was_paused = p;
                }
                let b = bg.load(Ordering::Relaxed);
                if b != was_bg {
                    unsafe { libc::setpriority(libc::PRIO_PROCESS, pid as libc::id_t, if b { 15 } else { 0 }) };
                    was_bg = b;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        })
    };

    let mut stderr = child.stderr.take().unwrap();
    let err_thread = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });

    let mut out = child.stdout.take().unwrap();
    let mut text = String::new();
    let mut errors = Vec::new();
    let mut cur: Vec<u8> = Vec::new();
    let mut buf = [0u8; 8192];
    let handle = |tok: &[u8], line_end: bool, text: &mut String, errors: &mut Vec<String>| {
        let s = String::from_utf8_lossy(tok);
        if let Some((pct, file)) = parse_progress(&s) {
            ctx.progress(pct, &file);
            return;
        }
        if line_end {
            let line = s.trim_end();
            text.push_str(line);
            text.push('\n');
            if is_error_line(line) {
                errors.push(line.trim().to_string());
            }
        }
    };
    loop {
        let n = match out.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => break,
        };
        for &b in &buf[..n] {
            match b {
                8 | b'\r' => {
                    if !cur.is_empty() {
                        handle(&cur, false, &mut text, &mut errors);
                        cur.clear();
                    }
                }
                b'\n' => {
                    handle(&cur, true, &mut text, &mut errors);
                    cur.clear();
                }
                _ => cur.push(b),
            }
        }
    }
    if !cur.is_empty() {
        handle(&cur, true, &mut text, &mut errors);
    }
    let status = child.wait()?;
    done.store(true, Ordering::Relaxed);
    let _ = monitor.join();
    let err_text = err_thread.join().unwrap_or_default();
    for line in err_text.lines() {
        let l = line.trim();
        if !l.is_empty() && !errors.iter().any(|e| e == l) {
            errors.push(l.to_string());
        }
    }
    text.push_str(&err_text);
    if ctx.cancelled() {
        return Err(OpError::Cancelled);
    }
    let password_problem = is_password_problem(&text);
    Ok(Run { code: status.code().unwrap_or(-1), password_problem, errors, text })
}

pub fn common_args() -> Vec<String> {
    vec!["-sccUTF-8".into(), "-scsUTF-8".into(), "-bsp1".into(), "-bse1".into()]
}

pub fn pw_arg(pw: Option<&str>) -> Option<String> {
    pw.map(|p| format!("-p{p}"))
}

fn parse_time(s: &str) -> Option<i64> {
    use chrono::{Local, NaiveDateTime, TimeZone};
    let s = s.get(..19)?;
    let ndt = NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").ok()?;
    Local.from_local_datetime(&ndt).earliest().map(|d| d.timestamp())
}

fn flag(m: &HashMap<String, String>, k: &str) -> bool {
    m.get(k).map(|v| v.trim() == "+").unwrap_or(false)
}

fn entry_from(m: &HashMap<String, String>) -> Option<Entry> {
    let path = m.get("Path")?.clone();
    let attrs = m.get("Attributes").cloned().unwrap_or_default();
    let is_dir = flag(m, "Folder") || attrs.starts_with('D');
    Some(Entry {
        path,
        is_dir,
        size: m.get("Size").and_then(|v| v.trim().parse().ok()).unwrap_or(0),
        packed: m.get("Packed Size").and_then(|v| v.trim().parse().ok()),
        mtime: m.get("Modified").and_then(|v| parse_time(v)),
        crc: m.get("CRC").cloned().unwrap_or_default(),
        method: m.get("Method").cloned().unwrap_or_default(),
        attrs,
        encrypted: flag(m, "Encrypted"),
        synthetic: false,
        unsafe_path: false,
    })
}

/// Parses `7z l -slt` output.
pub fn parse_listing(text: &str) -> (Vec<Entry>, Props) {
    let mut entries = Vec::new();
    let mut props_map: HashMap<String, String> = HashMap::new();
    let mut cur: HashMap<String, String> = HashMap::new();
    let mut last_key = String::new();
    let mut state = 0;
    for line in text.lines() {
        match state {
            0 => {
                if line == "--" {
                    state = 1;
                }
            }
            1 => {
                if line.starts_with("----------") {
                    state = 2;
                    continue;
                }
                if let Some((k, v)) = line.split_once(" = ") {
                    last_key = k.to_string();
                    props_map.insert(k.to_string(), v.to_string());
                } else if let Some(k) = line.strip_suffix(" =") {
                    last_key = k.to_string();
                    props_map.insert(k.to_string(), String::new());
                } else if !line.is_empty() && last_key == "Comment" {
                    let v = props_map.entry(last_key.clone()).or_default();
                    v.push('\n');
                    v.push_str(line);
                }
            }
            _ => {
                if line.is_empty() {
                    if let Some(e) = entry_from(&cur) {
                        entries.push(e);
                    }
                    cur.clear();
                } else if let Some((k, v)) = line.split_once(" = ") {
                    last_key = k.to_string();
                    cur.insert(k.to_string(), v.to_string());
                } else if let Some(k) = line.strip_suffix(" =") {
                    last_key = k.to_string();
                    cur.insert(k.to_string(), String::new());
                } else if let Some(v) = cur.get_mut(&last_key) {
                    v.push('\n');
                    v.push_str(line);
                }
            }
        }
    }
    if let Some(e) = entry_from(&cur) {
        entries.push(e);
    }
    let chars = props_map.get("Characteristics").cloned().unwrap_or_default();
    let props = Props {
        kind: props_map.get("Type").cloned().unwrap_or_default(),
        method: props_map.get("Method").cloned().unwrap_or_default(),
        comment: unwrap_comment(props_map.get("Comment").map(String::as_str).unwrap_or("")),
        physical_size: props_map.get("Physical Size").and_then(|v| v.parse().ok()),
        solid: flag(&props_map, "Solid"),
        headers_encrypted: false,
        multivolume: flag(&props_map, "Multivolume"),
        volumes: props_map.get("Volumes").and_then(|v| v.parse().ok()).unwrap_or(0),
        locked: chars.contains("Lock"),
        recovery: chars.contains("Recovery"),
    };
    (entries, props)
}

/// 7-Zip prints multi-line comments as "{", the lines, "}".
fn unwrap_comment(raw: &str) -> String {
    let t = raw.trim();
    match t.strip_prefix('{').and_then(|r| r.strip_suffix('}')) {
        Some(inner) if t.contains('\n') => inner.trim_matches('\n').to_string(),
        _ => t.to_string(),
    }
}

pub fn list(ctx: &Ctx, exe: &Path, archive: &Path, pw: Option<&str>) -> OpResult<(Vec<Entry>, Props)> {
    let mut args = vec!["l".to_string(), "-slt".into(), "-sccUTF-8".into(), "-scsUTF-8".into()];
    if let Some(p) = pw_arg(pw) {
        args.push(p);
    }
    args.push(archive.to_string_lossy().to_string());
    let r = run(ctx, exe, &args, None)?;
    if r.password_problem {
        return Err(OpError::NeedPassword);
    }
    let (entries, props) = parse_listing(&r.text);
    if r.code >= 2 && entries.is_empty() {
        return Err(OpError::Failed(r.error_text("Cannot open the file as an archive")));
    }
    Ok((entries, props))
}

#[cfg(test)]
pub fn parse_progress_for_fuzz(s: &str) -> Option<(u32, String)> {
    parse_progress(s)
}

#[cfg(test)]
pub fn unwrap_comment_for_fuzz(s: &str) -> String {
    unwrap_comment(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn progress_parse() {
        assert_eq!(parse_progress("  45% 12 - d/sub/big.bin"), Some((45, "d/sub/big.bin".into())));
        assert_eq!(parse_progress("  0%"), Some((0, String::new())));
        assert_eq!(parse_progress("100% 3 + a b.txt"), Some((100, "a b.txt".into())));
        assert_eq!(parse_progress("Path = x"), None);
        assert_eq!(unwrap_comment("{\nline 1\nline 2\n}"), "line 1\nline 2");
        assert_eq!(unwrap_comment("single"), "single");
        assert_eq!(unwrap_comment("{braces}"), "{braces}", "a one-line comment keeps its braces");
        assert_eq!(parse_progress("Processing: 12.3%"), Some((12, String::new())));
        assert_eq!(parse_progress("Repairing: 100.0%"), Some((100, String::new())));
        assert_eq!(parse_progress("ERROR: 50%x"), None);
        assert_eq!(parse_progress("C:/50%"), None);
    }
}
