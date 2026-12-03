//! Persistent job log: one entry per finished job in $XDG_STATE_HOME/koffer/koffer.log
//! (~/.local/state/koffer/koffer.log), rotated to koffer.log.1 at 1 MB. Local only.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const MAX_BYTES: u64 = 1024 * 1024;
const MAX_DETAIL_LINES: usize = 50;
static LOCK: Mutex<()> = Mutex::new(());

pub fn path() -> PathBuf {
    // tests never touch the user's real log
    if cfg!(test) {
        return crate::core::util::temp_root().join("test-state/koffer/koffer.log");
    }
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state"));
    base.join("koffer").join("koffer.log")
}

/// Appends one entry to the default log. Errors are ignored: logging must never break a job.
pub fn record(source: &str, kind: &str, title: &str, ok: bool, message: &str, details: &[String]) {
    let _ = append_to(&path(), source, kind, title, ok, message, details);
}

pub fn append_to(file: &Path, source: &str, kind: &str, title: &str, ok: bool, message: &str, details: &[String]) -> std::io::Result<()> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if std::fs::metadata(file).map(|m| m.len() > MAX_BYTES).unwrap_or(false) {
        let _ = std::fs::rename(file, file.with_extension("log.1"));
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(file)?;
    let when = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    let status = if ok { "ok" } else if message == "cancelled" { "cancelled" } else { "FAILED" };
    writeln!(f, "[{when}] {source} {kind}: {status} - {title}")?;
    if !message.is_empty() && message != "cancelled" {
        for line in message.lines() {
            writeln!(f, "    {line}")?;
        }
    }
    for d in details.iter().take(MAX_DETAIL_LINES) {
        writeln!(f, "    | {d}")?;
    }
    if details.len() > MAX_DETAIL_LINES {
        writeln!(f, "    | ... {} more lines", details.len() - MAX_DETAIL_LINES)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::util;

    #[test]
    fn appends_and_rotates() {
        let d = util::new_temp_dir("log");
        let f = d.join("koffer.log");
        append_to(&f, "gui", "extract", "Extracting a.zip", true, "", &[]).unwrap();
        append_to(&f, "cli", "test", "Testing b.7z", false, "Errors were found", &["CRC Failed : x.txt".into()]).unwrap();
        let text = std::fs::read_to_string(&f).unwrap();
        assert!(text.contains("gui extract: ok - Extracting a.zip"));
        assert!(text.contains("cli test: FAILED - Testing b.7z") && text.contains("| CRC Failed : x.txt"));
        // past 1 MB the log is rotated
        std::fs::write(&f, vec![b'x'; (MAX_BYTES + 10) as usize]).unwrap();
        append_to(&f, "gui", "add", "Creating c.7z", true, "", &[]).unwrap();
        assert!(d.join("koffer.log.1").exists());
        assert!(std::fs::metadata(&f).unwrap().len() < 1000);
    }
}
