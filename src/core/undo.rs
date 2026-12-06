//! One-step undo for archive changes. Before an existing archive is modified, a copy is kept in
//! $XDG_CACHE_HOME/koffer/undo (archives up to MAX_BYTES). After the change succeeds, the
//! archive's new size and time are recorded; undo restores the copy only if the archive is still
//! exactly as that change left it, so newer work is never thrown away.

use super::job::{OpError, OpResult};
use super::util;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Archives larger than this get no undo copy (keeps the cache from filling the disk).
pub const MAX_BYTES: u64 = 1 << 30;
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Slot {
    pub archive: String,
    pub label: String,
    pub time: i64,
    pub after_size: Option<u64>,
    pub after_mtime: Option<i64>,
}

pub fn dir() -> PathBuf {
    // tests run in parallel threads: each gets its own slot
    if cfg!(test) {
        return util::temp_root().join(format!("test-undo-{:?}", std::thread::current().id()).replace(['(', ')'], ""));
    }
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache"));
    base.join("koffer").join("undo")
}

fn copy_path() -> PathBuf {
    dir().join("archive.bin")
}

fn slot_path() -> PathBuf {
    dir().join("slot.json")
}

fn read_slot() -> Option<Slot> {
    serde_json::from_str(&std::fs::read_to_string(slot_path()).ok()?).ok()
}

fn state_of(p: &Path) -> Option<(u64, i64)> {
    let md = std::fs::metadata(p).ok()?;
    Some((md.len(), util::mtime_of(&md)?))
}

/// Copies `path` into the undo slot (replacing the previous one). Returns false when the archive
/// is too large (the old slot is dropped too, since it no longer describes the latest change).
pub fn snapshot(path: &Path, label: &str) -> bool {
    snapshot_limited(path, label, MAX_BYTES)
}

pub fn snapshot_limited(path: &Path, label: &str, max: u64) -> bool {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = std::fs::remove_dir_all(dir());
    let Some((size, _)) = state_of(path) else { return false };
    if size > max || std::fs::create_dir_all(dir()).is_err() || std::fs::copy(path, copy_path()).is_err() {
        let _ = std::fs::remove_dir_all(dir());
        return false;
    }
    let slot = Slot { archive: path.to_string_lossy().to_string(), label: label.to_string(), time: chrono::Local::now().timestamp(), after_size: None, after_mtime: None };
    std::fs::write(slot_path(), serde_json::to_string(&slot).unwrap_or_default()).is_ok()
}

/// Records the archive's state after a successful change; only then can it be undone.
pub fn commit(path: &Path) {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let (Some(mut slot), Some((size, mtime))) = (read_slot(), state_of(path)) {
        if slot.archive == path.to_string_lossy() {
            slot.after_size = Some(size);
            slot.after_mtime = Some(mtime);
            let _ = std::fs::write(slot_path(), serde_json::to_string(&slot).unwrap_or_default());
        }
    }
}

/// Renames the change in the undo slot, e.g. when it was carried into an outer archive.
pub fn relabel(label: &str) {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(mut slot) = read_slot() {
        slot.label = label.to_string();
        let _ = std::fs::write(slot_path(), serde_json::to_string(&slot).unwrap_or_default());
    }
}

/// Drops the undo slot (the change failed, or it was undone).
pub fn discard() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = std::fs::remove_dir_all(dir());
}

/// The change that can be undone, if any.
pub fn info() -> Option<Slot> {
    let slot = read_slot()?;
    (slot.after_size.is_some() && copy_path().is_file()).then_some(slot)
}

/// Puts the archive back as it was before the last change. Refuses when the archive has been
/// changed again since (or is gone), so no newer work is lost.
pub fn restore() -> OpResult<PathBuf> {
    let slot = info().ok_or_else(|| OpError::Failed("There is nothing to undo.".into()))?;
    let path = PathBuf::from(&slot.archive);
    match state_of(&path) {
        None => return Err(OpError::Failed(format!("{} no longer exists, so the change cannot be undone.", path.display()))),
        Some(now) if Some(now) != slot.after_size.zip(slot.after_mtime) => {
            return Err(OpError::Failed(format!(
                "{} has been changed again since \"{}\". Undoing now would lose those newer changes, so it was not done.",
                util::file_name_of(&path),
                slot.label
            )))
        }
        _ => {}
    }
    let tmp = path.with_file_name(format!(".{}.koffer-undo-{}.tmp", util::file_name_of(&path), std::process::id()));
    std::fs::copy(copy_path(), &tmp).map_err(|e| OpError::Failed(format!("Cannot restore {}: {e}", path.display())))?;
    if let Err(e) = std::fs::rename(&tmp, &path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(OpError::Failed(format!("Cannot restore {}: {e}", path.display())));
    }
    discard();
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::job::{Choice, Ctx};
    use crate::core::ops::{self, AddSpec};
    use std::fs;

    fn zip(d: &Path) -> PathBuf {
        fs::create_dir_all(d.join("src")).unwrap();
        fs::write(d.join("src/a.txt"), "alpha").unwrap();
        fs::write(d.join("src/b.txt"), "bravo").unwrap();
        let ctx = Ctx::silent(Choice::Yes);
        ops::add(&ctx, &AddSpec { archive: d.join("u.zip").to_string_lossy().into(), format: "zip".into(), level: 3, base_dir: d.join("src").to_string_lossy().into(), items: vec!["a.txt".into(), "b.txt".into()], ..Default::default() }).unwrap();
        d.join("u.zip")
    }

    #[test]
    fn undo_restores_the_archive_before_the_last_change() {
        let d = util::new_temp_dir("undo");
        let arc = zip(&d);
        let ctx = Ctx::silent(Choice::Yes);
        assert!(info().is_none(), "creating a new archive is not an undoable change");
        let mut o = ops::open(&ctx, &arc).unwrap();
        ops::delete(&ctx, &mut o, &["a.txt".into()]).unwrap();
        let slot = info().expect("delete can be undone");
        assert!(slot.label.contains("a.txt") && slot.label.contains("u.zip"), "{}", slot.label);
        assert!(ops::open(&ctx, &arc).unwrap().index.get("a.txt").is_none());
        restore().unwrap();
        assert!(ops::open(&ctx, &arc).unwrap().index.get("a.txt").is_some(), "the deleted file is back");
        assert!(info().is_none(), "undo is one step");
    }

    #[test]
    fn undo_refuses_when_the_archive_changed_again() {
        let d = util::new_temp_dir("undo-changed");
        let arc = zip(&d);
        let ctx = Ctx::silent(Choice::Yes);
        ops::set_comment(&ctx, &arc, "first").unwrap();
        assert!(info().is_some());
        // someone else changes the archive afterwards (different size)
        let mut bytes = fs::read(&arc).unwrap();
        bytes.extend_from_slice(b"junk");
        fs::write(&arc, bytes).unwrap();
        let err = restore().unwrap_err().to_string();
        assert!(err.contains("changed again"), "{err}");
    }

    #[test]
    fn large_archives_and_failed_changes_leave_nothing_to_undo() {
        let d = util::new_temp_dir("undo-limits");
        let arc = zip(&d);
        assert!(!snapshot_limited(&arc, "x", 10), "over the size limit: no copy");
        assert!(info().is_none());
        let ctx = Ctx::silent(Choice::Yes);
        let mut o = ops::open(&ctx, &arc).unwrap();
        assert!(ops::rename(&ctx, &mut o, "a.txt", "b.txt").is_err(), "renaming onto an existing name fails");
        assert!(info().is_none(), "a failed change cannot be undone");
    }
}
