//! High level archive operations used by the UI: open, extract (with merge rules), test, add,
//! delete, rename, repair. Picks the right backend per archive type.

use super::entry::{is_under, normalize, Index, Props};
use super::job::{Choice, Conflict, Ctx, OpError, OpResult};
use super::sevenzip::{self, common_args, pw_arg, Run};
use super::rarfmt;
use super::tarfmt::{self, Comp};
use super::freearc;
use super::util;
use super::zipfmt;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    SevenZip,
    Tar,
    Rar,
    None,
}

#[derive(Clone, Debug, Serialize)]
pub struct Format {
    pub id: &'static str,
    pub label: &'static str,
    pub ext: &'static str,
    pub available: bool,
    pub password: bool,
    #[serde(rename = "encryptNames")]
    pub encrypt_names: bool,
    pub solid: bool,
    pub volumes: bool,
    pub dict: bool,
    pub recovery: bool,
    pub lock: bool,
}

pub fn formats() -> Vec<Format> {
    let f = |id, label, ext| Format {
        id,
        label,
        ext,
        available: true,
        password: false,
        encrypt_names: false,
        solid: false,
        volumes: false,
        dict: false,
        recovery: false,
        lock: false,
    };
    let has_rar = util::rar().is_some();
    vec![
        // without the `rar` tool the built-in writer (Rawr) can still make new archives
        Format { password: true, encrypt_names: true, solid: true, volumes: has_rar, dict: has_rar, recovery: has_rar, lock: has_rar, ..f("rar", "RAR", ".rar") },
        Format { password: true, encrypt_names: true, solid: true, volumes: true, dict: true, ..f("7z", "7Z", ".7z") },
        Format { password: true, volumes: true, ..f("zip", "ZIP", ".zip") },
        f("tar", "TAR", ".tar"),
        f("tar.gz", "TAR.GZ", ".tar.gz"),
        f("tar.bz2", "TAR.BZ2", ".tar.bz2"),
        f("tar.xz", "TAR.XZ", ".tar.xz"),
        f("tar.zst", "TAR.ZST", ".tar.zst"),
        f("sfx", "SFX (.sh)", ".sh"),
    ]
}

pub fn format_id_for(path: &Path) -> Option<&'static str> {
    let n = path.file_name()?.to_string_lossy().to_lowercase();
    if let Some(c) = tarfmt::comp_for(path) {
        return Some(match c {
            Comp::None => "tar",
            Comp::Gzip => "tar.gz",
            Comp::Bzip2 => "tar.bz2",
            Comp::Xz => "tar.xz",
            Comp::Zstd => "tar.zst",
        });
    }
    if n.ends_with(".7z") {
        Some("7z")
    } else if n.ends_with(".zip") || n.ends_with(".jar") {
        Some("zip")
    } else if n.ends_with(".rar") {
        Some("rar")
    } else {
        None
    }
}

fn is_multivolume_name(path: &Path) -> bool {
    let n = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    (n.ends_with(".rar") && util::strip_archive_ext(&n).len() + 4 < n.len())
        || (n.len() > 4 && n[n.len() - 4..].starts_with('.') && n[n.len() - 3..].chars().all(|c| c.is_ascii_digit()))
}

pub fn reader_for(path: &Path) -> Tool {
    if tarfmt::comp_for(path).is_some() {
        Tool::Tar
    } else {
        Tool::SevenZip
    }
}

pub fn writer_for(path: &Path) -> Tool {
    if is_multivolume_name(path) {
        return Tool::None;
    }
    match format_id_for(path) {
        Some("7z") | Some("zip") => Tool::SevenZip,
        Some("rar") if util::rar().is_some() => Tool::Rar,
        Some("rar") => Tool::None,
        Some(_) => Tool::Tar,
        None => Tool::None,
    }
}

fn seven() -> OpResult<&'static Path> {
    util::seven_zip().ok_or_else(|| OpError::Failed("7-Zip (7z) is not installed. Install the 7zip package.".into()))
}

fn rar_exe() -> OpResult<&'static Path> {
    util::rar().ok_or_else(|| OpError::Failed("The 'rar' command line tool is required for this operation but is not installed.".into()))
}

static DEFAULT_PW: Mutex<Option<String>> = Mutex::new(None);

pub fn set_default_password(pw: Option<String>) {
    *DEFAULT_PW.lock().unwrap() = pw.filter(|p| !p.is_empty());
}

pub fn default_password() -> Option<String> {
    DEFAULT_PW.lock().unwrap().clone()
}

static TRASH_FN: OnceLock<fn(&str) -> bool> = OnceLock::new();

pub fn set_trash_fn(f: fn(&str) -> bool) {
    let _ = TRASH_FN.set(f);
}

/// Moves a path to the trash; falls back to permanent deletion only if no trash handler is set.
pub fn trash(path: &Path) -> bool {
    match TRASH_FN.get() {
        Some(f) => f(&path.to_string_lossy()),
        None => {
            if path.is_dir() {
                std::fs::remove_dir_all(path).is_ok()
            } else {
                std::fs::remove_file(path).is_ok()
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Opened {
    pub path: PathBuf,
    pub index: Index,
    pub props: Props,
    pub password: Option<String>,
}

impl Opened {
    pub fn name(&self) -> String {
        util::file_name_of(&self.path)
    }
}

pub fn open(ctx: &Ctx, path: &Path) -> OpResult<Opened> {
    if freearc::is_freearc(path) {
        let (entries, props) = freearc::list(path)?;
        return Ok(Opened { path: path.to_path_buf(), index: Index::new(entries), props, password: None });
    }
    // plain ZIPs are listed by the built-in reader; anything odd goes to 7-Zip below
    if zipfmt::handles(path) {
        if let Ok((entries, props)) = zipfmt::list(path) {
            return Ok(Opened { path: path.to_path_buf(), index: Index::new(entries), props, password: None });
        }
    }
    match reader_for(path) {
        Tool::Tar => {
            let entries = tarfmt::list_with(Some(ctx), path)?;
            let comp = tarfmt::comp_for(path).unwrap_or(Comp::None);
            let props = Props {
                kind: comp.name().into(),
                method: comp.name().into(),
                physical_size: super::memarc::len(path),
                ..Default::default()
            };
            Ok(Opened { path: path.to_path_buf(), index: Index::new(entries), props, password: None })
        }
        _ => {
            let exe = seven()?;
            let mut pw = default_password();
            let mut asked = false;
            loop {
                match sevenzip::list(ctx, exe, path, pw.as_deref()) {
                    Ok((entries, mut props)) => {
                        props.headers_encrypted = asked;
                        return Ok(Opened { path: path.to_path_buf(), index: Index::new(entries), props, password: pw });
                    }
                    Err(OpError::NeedPassword) => {
                        let wrong = pw.is_some();
                        asked = true;
                        pw = Some(ctx.ask_password(&path.to_string_lossy(), wrong).ok_or(OpError::Cancelled)?);
                    }
                    Err(e) => return Err(e),
                }
            }
        }
    }
}

/// Runs a 7-Zip/RAR command, asking for a password (and retrying) when needed.
fn run_with_password(
    ctx: &Ctx,
    arc: &mut Opened,
    needs_pw_upfront: bool,
    mut make: impl FnMut(Option<&str>) -> (PathBuf, Vec<String>, Option<PathBuf>),
) -> OpResult<Run> {
    if arc.password.is_none() {
        arc.password = default_password();
    }
    if arc.password.is_none() && needs_pw_upfront {
        arc.password = Some(ctx.ask_password(&arc.path.to_string_lossy(), false).ok_or(OpError::Cancelled)?);
    }
    loop {
        let (exe, args, cwd) = make(arc.password.as_deref());
        let r = sevenzip::run(ctx, &exe, &args, cwd.as_deref())?;
        if r.password_problem {
            let wrong = arc.password.is_some();
            arc.password = Some(ctx.ask_password(&arc.path.to_string_lossy(), wrong).ok_or(OpError::Cancelled)?);
            continue;
        }
        return Ok(r);
    }
}

fn write_list(lines: &[String]) -> OpResult<PathBuf> {
    let p = util::new_temp_dir("list").join("files.txt");
    std::fs::write(&p, lines.join("\n") + "\n")?;
    Ok(p)
}

/// Hands the contents of the files `paths` (archive paths) to `found(path, data, whole size)`, at
/// most `limit` bytes of each. ZIP and tar archives are read straight into memory; other formats
/// (and encrypted ZIP entries) are extracted to a temporary folder that is removed again.
/// Returns whether that temporary folder was needed.
pub fn read_entries(ctx: &Ctx, arc: &mut Opened, paths: &[String], limit: u64, found: &mut dyn FnMut(&str, Vec<u8>, u64)) -> OpResult<bool> {
    let wanted: Vec<String> = paths.iter().map(|p| normalize(p)).filter(|p| arc.index.get(p).is_some_and(|e| !e.is_dir)).collect();
    if wanted.is_empty() {
        return Ok(false);
    }
    if zipfmt::handles(&arc.path) {
        match zipfmt::read_entries(ctx, &arc.path, &wanted, limit, found) {
            Ok(()) => return Ok(false),
            Err(Ok(e)) => return Err(e),
            Err(Err(_fallback)) => {}
        }
    } else if reader_for(&arc.path) == Tool::Tar && !freearc::is_freearc(&arc.path) {
        tarfmt::read_entries(ctx, &arc.path, &wanted, limit, found)?;
        return Ok(false);
    }
    let tmp = util::new_temp_dir("read");
    let needed: u64 = wanted.iter().filter_map(|p| arc.index.get(p)).map(|e| e.size).sum();
    if let Err(m) = util::check_space(needed, &tmp) {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(OpError::Failed(m));
    }
    let r = extract_raw(ctx, arc, &wanted, &tmp).map(|_| {
        for w in &wanted {
            let file = tmp.join(w);
            let Ok(meta) = std::fs::symlink_metadata(&file) else { continue };
            if !meta.is_file() {
                continue;
            }
            let mut data = Vec::new();
            if std::fs::File::open(&file).and_then(|f| std::io::Read::read_to_end(&mut std::io::Read::take(f, limit), &mut data)).is_ok() {
                found(w, data, meta.len());
            }
        }
    });
    let _ = std::fs::remove_dir_all(&tmp);
    r.map(|_| true)
}

/// Extracts `sel` (archive paths, empty = all) with full paths into `dest` (overwriting).
pub fn extract_raw(ctx: &Ctx, arc: &mut Opened, sel: &[String], dest: &Path) -> OpResult<Vec<String>> {
    std::fs::create_dir_all(dest)?;
    if freearc::is_freearc(&arc.path) {
        freearc::extract(ctx, &arc.path, dest, sel)?;
        return Ok(ctx.messages());
    }
    if zipfmt::handles(&arc.path) {
        match zipfmt::extract(ctx, &arc.path, dest, sel) {
            Ok(()) => return Ok(ctx.messages()),
            Err(Ok(e)) => return Err(e),
            Err(Err(_fallback)) => {} // encrypted or unsupported: let 7-Zip do it
        }
    }
    match reader_for(&arc.path) {
        Tool::Tar => {
            tarfmt::extract(ctx, &arc.path, dest, sel)?;
            Ok(ctx.messages())
        }
        _ => {
            let exe = seven()?.to_path_buf();
            let list = if sel.is_empty() { None } else { Some(write_list(sel)?) };
            let needs = arc.index.under(sel).any(|e| e.encrypted);
            ctx.estimate_bytes(arc.index.under(sel).map(|e| e.size).sum());
            let archive = arc.path.to_string_lossy().to_string();
            let r = run_with_password(ctx, arc, needs, |pw| {
                let mut a = vec!["x".to_string(), "-y".into(), "-aoa".into(), "-spd".into(), format!("-o{}", dest.display())];
                a.extend(common_args());
                a.extend(pw_arg(pw));
                a.push(archive.clone());
                if let Some(l) = &list {
                    a.push(format!("@{}", l.display()));
                }
                (exe.clone(), a, None)
            })?;
            for e in &r.errors {
                ctx.msg(e.clone());
            }
            if !r.ok() {
                return Err(OpError::Failed(r.error_text("Extraction failed")));
            }
            Ok(r.errors)
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct ExtractOpts {
    pub dest: String,
    #[serde(default)]
    pub update: u8, // 0 replace, 1 update, 2 freshen existing only
    #[serde(default)]
    pub overwrite: u8, // 0 ask, 1 overwrite, 2 skip, 3 rename automatically
    #[serde(default)]
    pub paths: u8, // 0 relative to current folder, 1 full paths, 2 no paths
    #[serde(default, rename = "keepBroken")]
    pub keep_broken: bool,
    /// Ask before extracting archives that look dangerous (see `safety_report`).
    #[serde(default)]
    pub safety: bool,
}

#[derive(Default)]
struct MergeState {
    yes_all: bool,
    no_all: bool,
}

fn conflict_info(src: &Path, dst: &Path) -> Conflict {
    let a = std::fs::metadata(dst).ok();
    let b = std::fs::metadata(src).ok();
    let size = |m: &Option<std::fs::Metadata>| m.as_ref().map(|m| format!("{} bytes", util::group(m.len()))).unwrap_or_default();
    let time = |m: &Option<std::fs::Metadata>| util::fmt_time_long(m.as_ref().and_then(util::mtime_of));
    Conflict {
        path: dst.to_string_lossy().to_string(),
        name: util::file_name_of(dst),
        existing_size: size(&a),
        existing_time: time(&a),
        new_size: size(&b),
        new_time: time(&b),
    }
}

fn mtime(p: &Path) -> i64 {
    std::fs::symlink_metadata(p).ok().as_ref().and_then(util::mtime_of).unwrap_or(0)
}

fn merge_file(ctx: &Ctx, src: &Path, dst: &Path, o: &ExtractOpts, st: &mut MergeState) -> OpResult<()> {
    let target_md = std::fs::symlink_metadata(dst);
    let Ok(tmd) = target_md else {
        if o.update == 2 {
            return Ok(());
        }
        std::fs::rename(src, dst)?;
        return Ok(());
    };
    if o.update >= 1 && mtime(src) <= mtime(dst) {
        return Ok(());
    }
    let mut target = dst.to_path_buf();
    let replace = match o.overwrite {
        1 => true,
        2 => false,
        3 => {
            target = util::unique_path(dst);
            true
        }
        _ => {
            if st.yes_all {
                true
            } else if st.no_all {
                false
            } else {
                let (c, new_name) = ctx.ask_conflict(&conflict_info(src, dst));
                match c {
                    Choice::Yes => true,
                    Choice::YesAll => {
                        st.yes_all = true;
                        true
                    }
                    Choice::No => false,
                    Choice::NoAll => {
                        st.no_all = true;
                        false
                    }
                    Choice::Rename => {
                        target = match new_name.filter(|n| !n.trim().is_empty() && !n.contains('/')) {
                            Some(n) => util::unique_path(&dst.with_file_name(n.trim())),
                            None => util::unique_path(dst),
                        };
                        true
                    }
                    Choice::Cancel => return Err(OpError::Cancelled),
                }
            }
        }
    };
    if !replace {
        return Ok(());
    }
    if target == dst {
        if tmd.is_dir() {
            ctx.msg(format!("Cannot replace folder {} with a file", dst.display()));
            return Ok(());
        }
        std::fs::remove_file(dst)?;
    }
    std::fs::rename(src, &target)?;
    Ok(())
}

fn merge_dir(ctx: &Ctx, src: &Path, dst: &Path, o: &ExtractOpts, st: &mut MergeState, flatten: bool) -> OpResult<()> {
    std::fs::create_dir_all(dst)?;
    let mut kids: Vec<_> = std::fs::read_dir(src)?.filter_map(|e| e.ok()).collect();
    kids.sort_by_key(|e| e.file_name());
    for k in kids {
        ctx.checkpoint()?;
        let sp = k.path();
        let md = std::fs::symlink_metadata(&sp)?;
        if md.is_dir() {
            if flatten {
                merge_dir(ctx, &sp, dst, o, st, true)?;
                continue;
            }
            let tp = dst.join(k.file_name());
            match std::fs::symlink_metadata(&tp) {
                Ok(t) if t.is_dir() => merge_dir(ctx, &sp, &tp, o, st, false)?,
                Ok(_) => ctx.msg(format!("Cannot replace file {} with a folder", tp.display())),
                Err(_) => {
                    if o.update == 2 {
                        continue;
                    }
                    std::fs::rename(&sp, &tp)?;
                }
            }
        } else {
            merge_file(ctx, &sp, &dst.join(k.file_name()), o, st)?;
        }
    }
    Ok(())
}

/// Extracts `sel` (archive paths; empty = whole archive) into `o.dest` following WinRAR-style
/// update/overwrite/path rules. `base` is the archive folder the selection was made in.
pub fn extract(ctx: &Ctx, arc: &mut Opened, sel: &[String], base: &str, o: &ExtractOpts) -> OpResult<()> {
    let dest = PathBuf::from(&o.dest);
    // ask first, so answering "no" leaves no trace (not even an empty destination folder)
    if o.safety {
        let (serious, lines) = safety_report(&arc.index, sel);
        if serious && !ctx.confirm(&format!("{} may be unsafe to extract", arc.name()), &lines) {
            return Err(OpError::Cancelled);
        }
    }
    std::fs::create_dir_all(&dest).map_err(|e| OpError::Failed(format!("Cannot create {}: {e}", dest.display())))?;
    let needed: u64 = arc.index.under(sel).filter(|e| !e.is_dir).map(|e| e.size).sum();
    util::check_space(needed, &dest).map_err(OpError::Failed)?;
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let staging = dest.join(format!(".koffer-extract-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    util::register_temp(&staging);
    let raw = extract_raw(ctx, arc, sel, &staging);
    let result = (|| -> OpResult<()> {
        if let Err(e) = &raw {
            if !o.keep_broken || matches!(e, OpError::Cancelled) {
                return Err(OpError::Failed(e.to_string()));
            }
        }
        ctx.progress(100, "");
        let base = normalize(base);
        let (root, flatten) = match o.paths {
            1 => (staging.clone(), false),
            2 => (staging.clone(), true),
            _ if !sel.is_empty() && !base.is_empty() => (staging.join(&base), false),
            _ => (staging.clone(), false),
        };
        if root.is_dir() {
            merge_dir(ctx, &root, &dest, o, &mut MergeState::default(), flatten)?;
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&staging);
    util::unregister_temp(&staging);
    match (raw, result) {
        (_, Err(OpError::Cancelled)) | (Err(OpError::Cancelled), _) => Err(OpError::Cancelled),
        (_, Err(e)) => Err(e),
        (Err(e), Ok(())) => Err(e),
        (Ok(_), Ok(())) => Ok(()),
    }
}

/// What extracting would do to one file at the destination (see `plan_extract`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PlanAction {
    /// a folder or file in the way that extraction cannot replace
    Problem,
    /// "Ask before overwrite": the Replace dialog will come up for it
    Ask,
    Replace,
    Rename,
    Skip,
    New,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlanRow {
    /// where it would land, relative to the destination
    pub path: String,
    pub action: PlanAction,
    pub reason: String,
    #[serde(rename = "newSize")]
    pub new_size: u64,
    #[serde(rename = "newTime")]
    pub new_time: Option<i64>,
    #[serde(rename = "oldSize")]
    pub old_size: Option<u64>,
    #[serde(rename = "oldTime")]
    pub old_time: Option<i64>,
}

/// Preview of an extraction: counts per action, and the files that are not simply new.
#[derive(Clone, Debug, Default, Serialize)]
pub struct ExtractPlan {
    pub new: usize,
    pub replace: usize,
    pub ask: usize,
    pub rename: usize,
    pub skip: usize,
    pub problem: usize,
    /// existing folders that would get files (merged rather than created)
    #[serde(rename = "mergedFolders")]
    pub merged_folders: usize,
    pub rows: Vec<PlanRow>,
    /// more rows than `PLAN_ROWS` were left out of `rows` (the counts are complete)
    pub truncated: bool,
}

const PLAN_ROWS: usize = 5000;

/// Works out, without writing anything, what `extract` with these options would do to each file at
/// the destination. Mirrors `merge_dir` / `merge_file`: where a file lands (path mode, current
/// folder), "update" and "fresh existing only", the overwrite mode, and folders or files in the way.
pub fn plan_extract(index: &Index, sel: &[String], base: &str, o: &ExtractOpts) -> ExtractPlan {
    let dest = Path::new(&o.dest);
    let mut plan = ExtractPlan::default();
    if o.dest.trim().is_empty() || dest.is_relative() {
        return plan;
    }
    let base = normalize(base);
    let strip = o.paths == 0 && !sel.is_empty() && !base.is_empty();
    // what is at a relative path below dest: None = nothing, Some(true) = folder, Some(false) = file
    let mut seen: std::collections::HashMap<String, Option<bool>> = std::collections::HashMap::new();
    let mut probe = |rel: &str| -> Option<bool> {
        *seen.entry(rel.to_string()).or_insert_with(|| std::fs::symlink_metadata(dest.join(rel)).ok().map(|m| m.is_dir()))
    };
    let mut planned = std::collections::HashSet::new();
    let mut merged = std::collections::HashSet::new();
    let mut rows = Vec::new();
    for e in index.under(sel).filter(|e| !e.is_dir) {
        let rel = match o.paths {
            2 => e.path.rsplit('/').next().unwrap_or(&e.path).to_string(),
            _ if strip => match e.path.strip_prefix(&base).and_then(|r| r.strip_prefix('/')) {
                Some(r) => r.to_string(),
                None => continue, // outside the current folder: not extracted in this mode
            },
            _ => e.path.clone(),
        };
        if rel.is_empty() {
            continue;
        }
        let row = |action, reason: &str, old: Option<&std::fs::Metadata>| PlanRow {
            path: rel.clone(),
            action,
            reason: reason.to_string(),
            new_size: e.size,
            new_time: e.mtime,
            old_size: old.map(|m| m.len()),
            old_time: old.and_then(util::mtime_of),
        };
        // the folders it goes into: an existing file in the way blocks it, a missing one makes it new
        let mut parent_missing = false;
        let mut blocked = None;
        let mut last_existing = None;
        for (i, _) in rel.match_indices('/') {
            match probe(&rel[..i]) {
                Some(true) => last_existing = Some(rel[..i].to_string()),
                Some(false) => {
                    blocked = Some(rel[..i].to_string());
                    break;
                }
                None => {
                    parent_missing = true;
                    break;
                }
            }
        }
        // without paths, two files with the same name meet at the destination (the second one
        // conflicts with the first); with paths the archive holds each path once
        let dup = o.paths == 2 && planned.contains(&rel);
        let r = if let Some(b) = blocked {
            row(PlanAction::Problem, &format!("the file {b} is in the way of a folder"), None)
        } else if parent_missing || (!dup && probe(&rel).is_none()) {
            if o.update == 2 {
                row(PlanAction::Skip, "not at the destination (fresh existing only)", None)
            } else {
                row(PlanAction::New, "", None)
            }
        } else {
            let md = std::fs::symlink_metadata(dest.join(&rel)).ok();
            let twice = dup && md.is_none();
            let is_dir = md.as_ref().is_some_and(|m| m.is_dir());
            // same order as merge_file: the date check comes first, even against a folder
            if o.update >= 1 && !twice && e.mtime.is_some_and(|t| md.as_ref().and_then(util::mtime_of).is_some_and(|old| t <= old)) {
                row(PlanAction::Skip, if is_dir { "not newer than the folder with this name" } else { "not newer than the existing file" }, md.as_ref())
            } else if is_dir {
                if o.overwrite == 3 {
                    row(PlanAction::Rename, "a folder with this name exists", None)
                } else {
                    row(PlanAction::Problem, "a folder with this name exists", None)
                }
            } else {
                let why = if twice { "another file in the archive lands here too" } else { "already exists" };
                match o.overwrite {
                    1 => row(PlanAction::Replace, why, md.as_ref()),
                    2 => row(PlanAction::Skip, why, md.as_ref()),
                    3 => row(PlanAction::Rename, why, md.as_ref()),
                    _ => row(PlanAction::Ask, why, md.as_ref()),
                }
            }
        };
        if matches!(r.action, PlanAction::New | PlanAction::Replace | PlanAction::Ask | PlanAction::Rename) {
            if let Some(f) = last_existing {
                merged.insert(f);
            }
        }
        if r.action != PlanAction::Skip && r.action != PlanAction::Problem {
            planned.insert(rel.clone());
        }
        match r.action {
            PlanAction::New => plan.new += 1,
            PlanAction::Replace => plan.replace += 1,
            PlanAction::Ask => plan.ask += 1,
            PlanAction::Rename => plan.rename += 1,
            PlanAction::Skip => plan.skip += 1,
            PlanAction::Problem => plan.problem += 1,
        }
        if r.action != PlanAction::New {
            rows.push(r);
        }
    }
    // a folder counts once even when files land in its subfolders too
    plan.merged_folders = merged.iter().filter(|f| !merged.iter().any(|g| g != *f && is_under(f, g))).count();
    rows.sort_by(|a, b| a.action.cmp(&b.action).then_with(|| a.path.cmp(&b.path)));
    plan.truncated = rows.len() > PLAN_ROWS;
    rows.truncate(PLAN_ROWS);
    plan.rows = rows;
    plan
}

const PROGRAM_EXTS: &[&str] = &[
    ".sh", ".bash", ".run", ".appimage", ".bin", ".exe", ".msi", ".bat", ".cmd", ".com", ".scr", ".ps1", ".vbs", ".jar", ".py", ".pl",
];

/// Looks for signs of a dangerous archive among the entries that would be extracted.
/// Returns (serious, lines): serious problems should be confirmed by the user; the other lines
/// are notes shown alongside them.
pub fn safety_report(index: &Index, sel: &[String]) -> (bool, Vec<String>) {
    let files: Vec<&super::entry::Entry> = index.under(sel).filter(|e| !e.is_dir).collect();
    let mut serious = false;
    let mut lines = Vec::new();
    let total: u64 = files.iter().map(|e| e.size).sum();
    let packed: u64 = files.iter().filter_map(|e| e.packed).sum();
    if total > 1 << 30 && packed > 0 && total / packed.max(1) >= 100 {
        serious = true;
        lines.push(format!(
            "Unpacks to {} from only {} (ratio {}:1). This may be a decompression bomb that fills your disk.",
            util::human(total),
            util::human(packed),
            total / packed.max(1)
        ));
    }
    let escaping: Vec<&str> = index.under(sel).filter(|e| e.unsafe_path).map(|e| e.path.as_str()).collect();
    if !escaping.is_empty() {
        serious = true;
        lines.push(format!(
            "{} entries have absolute paths or \"..\" that try to leave the destination folder (e.g. {}). They will be kept inside it.",
            escaping.len(),
            escaping[0]
        ));
    }
    let launchers: Vec<&str> = files.iter().filter(|e| e.path.to_lowercase().ends_with(".desktop")).map(|e| e.path.as_str()).collect();
    if !launchers.is_empty() {
        serious = true;
        lines.push(format!(
            "Contains {} desktop launcher file(s) (e.g. {}). A launcher can look like a document but run a command when opened.",
            launchers.len(),
            launchers[0]
        ));
    }
    let is_exec = |e: &&super::entry::Entry| {
        let lower = e.path.to_lowercase();
        PROGRAM_EXTS.iter().any(|x| lower.ends_with(x)) || e.attrs.split_whitespace().any(|t| t.len() == 10 && t.starts_with('-') && t.as_bytes()[3] == b'x')
    };
    let programs: Vec<&str> = files.iter().copied().filter(|e| is_exec(e)).map(|e| e.path.as_str()).collect();
    if !programs.is_empty() {
        lines.push(format!("Contains {} program(s) or script(s) (e.g. {}). Only run them if you trust the source.", programs.len(), programs[0]));
    }
    let links = files.iter().filter(|e| e.attrs.split_whitespace().any(|t| t.len() == 10 && t.starts_with('l'))).count();
    if links > 0 {
        lines.push(format!("Contains {links} symbolic link(s)."));
    }
    (serious, lines)
}

/// Smart "Extract Here": a single top-level item lands right next to the archive; several items
/// go into a new folder named after the archive (made unique if that name is taken).
pub fn smart_dest(index: &Index, archive: &Path) -> PathBuf {
    let dir = archive.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    if index.children("").len() <= 1 {
        dir
    } else {
        util::unique_path(&dir.join(util::strip_archive_ext(&util::file_name_of(archive))))
    }
}

/// Extracts to a fresh temp folder with full paths; returns that folder.
/// Checks the space a temporary copy of `sel` needs before anything is written.
fn check_temp_space(index: &Index, sel: &[String], dir: &Path) -> OpResult<()> {
    let needed: u64 = index.under(sel).filter(|e| !e.is_dir).map(|e| e.size).sum();
    util::check_space(needed, dir).map_err(|m| OpError::Failed(format!("Cannot make a temporary copy. {m}")))
}

/// Extracts `sel` with full paths into a new temporary folder and returns it. Checks free space
/// first; on any failure the folder is removed again, so nothing half-written is left behind.
/// Where an archive opened inside another one came from, so changes to it can be written back.
#[derive(Clone, Debug)]
pub struct NestLink {
    pub parent: PathBuf,
    /// its archive path inside `parent`
    pub inner: String,
    pub password: Option<String>,
    pub encrypt_names: bool,
}

fn nest_links() -> &'static Mutex<std::collections::HashMap<PathBuf, NestLink>> {
    static L: OnceLock<Mutex<std::collections::HashMap<PathBuf, NestLink>>> = OnceLock::new();
    L.get_or_init(Mutex::default)
}

/// The archive `path` was opened from, when it was opened inside another archive.
pub fn nest_link(path: &Path) -> Option<NestLink> {
    nest_links().lock().unwrap().get(path).cloned()
}

/// After `path` (an archive opened inside another one) was changed, puts the new version back into
/// the archive it came from, and that one into its own, up to the real file on disk. Returns the
/// outer archives that changed, innermost first. Undo then restores the real file.
pub fn write_back(ctx: &Ctx, path: &Path) -> OpResult<Vec<PathBuf>> {
    let label = super::undo::info().map(|s| s.label);
    let mut changed = Vec::new();
    let mut cur = path.to_path_buf();
    while let Some(link) = nest_link(&cur) {
        super::memarc::materialize(&cur)?;
        let base = cur.parent().map(Path::to_path_buf).unwrap_or_default();
        let spec = AddSpec {
            archive: link.parent.to_string_lossy().into(),
            format: format_id_for(&link.parent).unwrap_or("7z").into(),
            level: 3,
            base_dir: base.to_string_lossy().into(),
            items: vec![util::file_name_of(&cur)],
            prefix: super::entry::parent(&link.inner).to_string(),
            password: link.password.clone().unwrap_or_default(),
            encrypt_names: link.encrypt_names,
            store_compressed: true,
            ..Default::default()
        };
        add(ctx, &spec).map_err(|e| OpError::Failed(format!("{} was changed, but it could not be put back into {}: {e}", util::file_name_of(&cur), util::file_name_of(&link.parent))))?;
        changed.push(link.parent.clone());
        cur = link.parent;
    }
    if let (Some(label), Some(root)) = (label, changed.last()) {
        super::undo::relabel(&format!("{label} (inside {})", util::file_name_of(root)));
    }
    Ok(changed)
}

/// Opens the archive `inner` (an archive path of a file) found inside `outer`. ZIP and tar archives
/// up to `memarc::MAX_BYTES` are read into memory and opened from there, leaving nothing on disk;
/// others are extracted to a temporary folder first. The second value says which way it went.
pub fn open_nested(ctx: &Ctx, outer: &mut Opened, inner: &str) -> OpResult<(Opened, bool)> {
    let inner = normalize(inner);
    let name = super::entry::base(&inner).to_string();
    let size = outer.index.get(&inner).map_or(u64::MAX, |e| e.size);
    let streamable = zipfmt::handles(Path::new(&name)) || tarfmt::comp_for(Path::new(&name)).is_some();
    if streamable && size <= super::memarc::MAX_BYTES {
        let mut data = None;
        read_entries(ctx, outer, std::slice::from_ref(&inner), super::memarc::MAX_BYTES, &mut |_, d, _| data = Some(d))?;
        let data = data.ok_or_else(|| OpError::Failed(format!("{name} could not be read from the archive")))?;
        let path = super::memarc::virtual_path(&name);
        super::memarc::register(&path, data);
        link_nested(outer, &inner, &path);
        return open(ctx, &path).map(|a| (a, true));
    }
    let tmp = extract_temp(ctx, outer, std::slice::from_ref(&inner))?;
    link_nested(outer, &inner, &tmp.join(&inner));
    open(ctx, &tmp.join(&inner)).map(|a| (a, false))
}

fn link_nested(outer: &Opened, inner: &str, path: &Path) {
    let link = NestLink { parent: outer.path.clone(), inner: inner.to_string(), password: outer.password.clone(), encrypt_names: outer.props.headers_encrypted };
    nest_links().lock().unwrap().insert(path.to_path_buf(), link);
}

pub fn extract_temp(ctx: &Ctx, arc: &mut Opened, sel: &[String]) -> OpResult<PathBuf> {
    let dir = util::new_temp_dir("view");
    let r = check_temp_space(&arc.index, sel, &dir).and_then(|_| extract_raw(ctx, arc, sel, &dir));
    match r {
        Ok(_) => Ok(dir),
        Err(e) => {
            let _ = std::fs::remove_dir_all(&dir);
            Err(e)
        }
    }
}

/// Tests archive integrity of `sel` (archive paths; empty = everything).
/// Problems are reported through `ctx.msg`; returns Ok(true) when clean.
pub fn test(ctx: &Ctx, arc: &mut Opened, sel: &[String]) -> OpResult<bool> {
    if freearc::is_freearc(&arc.path) {
        return freearc::test(ctx, &arc.path, sel);
    }
    if zipfmt::handles(&arc.path) {
        match zipfmt::test(ctx, &arc.path, sel) {
            Ok(clean) => return Ok(clean),
            Err(Ok(e)) => return Err(e),
            Err(Err(_fallback)) => {}
        }
    }
    match reader_for(&arc.path) {
        Tool::Tar => {
            tarfmt::test(ctx, &arc.path, sel)?;
            Ok(ctx.messages().is_empty())
        }
        _ => {
            let exe = seven()?.to_path_buf();
            let needs = arc.index.under(sel).any(|e| e.encrypted);
            ctx.estimate_bytes(arc.index.under(sel).map(|e| e.size).sum());
            let archive = arc.path.to_string_lossy().to_string();
            let list = if sel.is_empty() {
                None
            } else {
                let files: Vec<String> = arc.index.under(sel).filter(|e| !e.synthetic).map(|e| e.path.clone()).collect();
                Some(write_list(&files)?)
            };
            let r = run_with_password(ctx, arc, needs, |pw| {
                let mut a = vec!["t".to_string(), "-spd".into()];
                a.extend(common_args());
                a.extend(pw_arg(pw));
                a.push(archive.clone());
                if let Some(l) = &list {
                    a.push(format!("@{}", l.display()));
                }
                (exe.clone(), a, None)
            })?;
            for e in &r.errors {
                ctx.msg(e.clone());
            }
            Ok(r.code == 0 && r.errors.is_empty())
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct AddSpec {
    pub archive: String,
    pub format: String,
    pub level: usize, // 0 store .. 5 best
    pub dict: String,
    pub update: u8,
    #[serde(rename = "deleteAfter")]
    pub delete_after: bool,
    pub solid: bool,
    #[serde(rename = "testAfter")]
    pub test_after: bool,
    pub lock: bool,
    pub recovery: bool,
    pub password: String,
    #[serde(rename = "encryptNames")]
    pub encrypt_names: bool,
    #[serde(rename = "zipLegacy")]
    pub zip_legacy: bool,
    pub volume: String,
    pub excludes: String,
    #[serde(rename = "baseDir")]
    pub base_dir: String,
    pub items: Vec<String>,
    pub prefix: String,
    /// 0 = current time, 1 = newest file's time, 2 = keep the original time (existing archives)
    #[serde(rename = "archiveTime")]
    pub archive_time: u8,
    /// 7z and ZIP: store media and archives as they are instead of recompressing them
    #[serde(rename = "storeCompressed")]
    pub store_compressed: bool,
}

/// Files under `items` (relative to `cwd`, symlinks followed like 7-Zip does) that are already
/// compressed, as paths relative to `cwd`, with their total size. Names that 7-Zip would read as
/// wildcards stay with the other files.
fn precompressed_files(cwd: &Path, items: &[String]) -> (Vec<String>, u64) {
    fn walk(p: &Path, rel: &str, depth: u32, out: &mut Vec<String>, bytes: &mut u64) {
        let Ok(m) = std::fs::metadata(p) else { return };
        if m.is_dir() {
            if depth > 64 {
                return;
            }
            let Ok(rd) = std::fs::read_dir(p) else { return };
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                walk(&e.path(), &format!("{rel}/{name}"), depth + 1, out, bytes);
            }
        } else if m.is_file() && !rel.contains(['*', '?']) && util::file_is_precompressed(p) {
            out.push(rel.to_string());
            *bytes += m.len();
        }
    }
    let (mut out, mut bytes) = (Vec::new(), 0);
    for it in items {
        walk(&cwd.join(it), it.trim_end_matches('/'), 0, &mut out, &mut bytes);
    }
    (out, bytes)
}

fn seven_update_switch(update: u8) -> Option<&'static str> {
    match update {
        1 => Some("-up1q1r2x1y2z1w2"),
        2 => Some("-up1q1r0x1y2z1w2"),
        3 => Some("-up1q0r2x1y2z1w2"),
        _ => None,
    }
}

/// Creates a staging folder where `prefix/<item>` are symlinks to the real items, so 7-Zip stores
/// them under `prefix` inside the archive. Returns (cwd, item names relative to cwd).
fn stage_prefix(base: &Path, items: &[String], prefix: &str) -> OpResult<(PathBuf, Vec<String>)> {
    let prefix = normalize(prefix);
    if prefix.is_empty() {
        return Ok((base.to_path_buf(), items.to_vec()));
    }
    let stage = util::new_temp_dir("stage");
    let pdir = stage.join(&prefix);
    std::fs::create_dir_all(&pdir)?;
    let mut out = Vec::new();
    for it in items {
        let name = util::file_name_of(Path::new(it));
        std::os::unix::fs::symlink(base.join(it), pdir.join(&name))?;
        out.push(format!("{prefix}/{name}"));
    }
    Ok((stage, out))
}

/// Total size of the files under `p` (not following symlinks).
fn tree_bytes(p: &Path) -> u64 {
    match std::fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => std::fs::read_dir(p).map(|d| d.flatten().map(|e| tree_bytes(&e.path())).sum()).unwrap_or(0),
        Ok(m) if m.is_file() => m.len(),
        _ => 0,
    }
}

fn add_inner(ctx: &Ctx, s: &AddSpec) -> OpResult<()> {
    let base = PathBuf::from(&s.base_dir);
    let mut archive = PathBuf::from(&s.archive);
    if archive.is_relative() {
        archive = base.join(archive);
    }
    if s.items.is_empty() {
        return Err(OpError::Failed("No files to add".into()));
    }
    if let Some(dir) = archive.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let original_time = std::fs::metadata(&archive).and_then(|m| m.modified()).ok();
    let level = s.level.min(5);
    let excludes = util::split_masks(&s.excludes);
    let volume = util::parse_volume(&s.volume);
    let pw = Some(s.password.clone()).filter(|p| !p.is_empty());
    let fmt = if archive.exists() { format_id_for(&archive).unwrap_or(s.format.as_str()).to_string() } else { s.format.clone() };
    // 7-Zip and RAR report only percentages: these bytes turn them into a speed
    ctx.estimate_bytes(s.items.iter().map(|i| tree_bytes(&base.join(i))).sum());
    match fmt.as_str() {
        "sfx" => write_sfx(ctx, &archive, &base, &s.items, &s.prefix, level, &excludes)?,
        "tar" | "tar.gz" | "tar.bz2" | "tar.xz" | "tar.zst" => {
            let comp = match fmt.as_str() {
                "tar.gz" => Comp::Gzip,
                "tar.bz2" => Comp::Bzip2,
                "tar.xz" => Comp::Xz,
                "tar.zst" => Comp::Zstd,
                _ => Comp::None,
            };
            tarfmt::write(
                ctx,
                &tarfmt::WriteSpec {
                    archive: archive.clone(),
                    comp,
                    level,
                    base_dir: base.clone(),
                    items: s.items.clone(),
                    prefix: s.prefix.clone(),
                    deletes: vec![],
                    renames: vec![],
                    update: s.update,
                    excludes,
                },
            )?;
        }
        "rar" if util::rar().is_none() => {
            rarfmt::write(
                ctx,
                &rarfmt::WriteSpec {
                    archive: archive.clone(),
                    level,
                    solid: s.solid,
                    password: pw.clone(),
                    encrypt_names: s.encrypt_names,
                    base_dir: base.clone(),
                    items: s.items.clone(),
                    prefix: s.prefix.clone(),
                    excludes,
                },
            )?;
        }
        "rar" => {
            let exe = rar_exe()?;
            let mut a = vec!["a".to_string(), format!("-m{level}"), "-r".into(), "-y".into(), "-idc".into()];
            if !s.dict.is_empty() {
                a.push(format!("-md{}", s.dict.to_lowercase().replace(' ', "").replace("kb", "k").replace("mb", "m").replace("gb", "g")));
            }
            if s.solid {
                a.push("-s".into());
            }
            if s.recovery {
                a.push("-rr3%".into());
            }
            if s.lock {
                a.push("-k".into());
            }
            if let Some(p) = &pw {
                a.push(if s.encrypt_names { format!("-hp{p}") } else { format!("-p{p}") });
            }
            if volume > 0 {
                a.push(format!("-v{volume}b"));
            }
            for x in &excludes {
                a.push(format!("-x{x}"));
            }
            let prefix = normalize(&s.prefix);
            if !prefix.is_empty() {
                a.push(format!("-ap{prefix}"));
            }
            match s.update {
                1 => a.push("-u".into()),
                2 => a.push("-f".into()),
                3 => a.push("-as".into()),
                _ => {}
            }
            a.push("--".into());
            a.push(archive.to_string_lossy().to_string());
            a.extend(s.items.iter().cloned());
            let r = sevenzip::run(ctx, exe, &a, Some(&base))?;
            for e in &r.errors {
                ctx.msg(e.clone());
            }
            if !r.ok() {
                return Err(OpError::Failed(r.error_text("Archiving failed")));
            }
        }
        "7z" | "zip" => {
            let exe = seven()?;
            let (cwd, items) = stage_prefix(&base, &s.items, &s.prefix)?;
            // one pass per method: everything else compressed, then media and archives stored
            let args = |level: usize, update: u8| {
                let mut a = vec!["a".to_string(), format!("-t{fmt}"), format!("-mx={}", [0, 1, 3, 5, 7, 9][level])];
                if fmt == "7z" && level > 0 {
                    if !s.dict.is_empty() {
                        a.push(format!("-md={}", s.dict.to_lowercase().replace(' ', "").replace("kb", "k").replace("mb", "m").replace("gb", "g")));
                    }
                    a.push(format!("-ms={}", if s.solid { "on" } else { "off" }));
                }
                if let Some(p) = &pw {
                    a.push(format!("-p{p}"));
                    if fmt == "7z" && s.encrypt_names {
                        a.push("-mhe=on".into());
                    }
                    if fmt == "zip" {
                        a.push(if s.zip_legacy { "-mem=ZipCrypto".into() } else { "-mem=AES256".into() });
                    }
                }
                if volume > 0 {
                    a.push(format!("-v{volume}b"));
                }
                for x in &excludes {
                    a.push(format!("-xr!{x}"));
                }
                a.extend(seven_update_switch(update).map(String::from));
                a.extend(common_args());
                a.push(archive.to_string_lossy().to_string());
                a
            };
            let (stored, stored_bytes) =
                if s.store_compressed && level > 0 && volume == 0 { precompressed_files(&cwd, &items) } else { (vec![], 0) };
            let mut passes = Vec::new();
            if stored.is_empty() {
                let mut a = args(level, s.update);
                a.push(format!("@{}", write_list(&items)?.display()));
                passes.push((a, 100));
            } else {
                let total: u64 = items.iter().map(|i| tree_bytes(&cwd.join(i))).sum::<u64>().max(1);
                let first = (100 * total.saturating_sub(stored_bytes) / total) as u32;
                let list = write_list(&stored)?;
                let mut a = args(level, s.update);
                a.push(format!("@{}", write_list(&items)?.display()));
                a.push(format!("-x@{}", list.display()));
                passes.push((a, first));
                // "synchronize" would drop what the first pass added: only add or update here
                let mut b = args(0, if s.update == 3 { 1 } else { s.update });
                b.push(format!("@{}", list.display()));
                passes.push((b, 100));
            }
            let mut from = 0;
            for (a, to) in passes {
                ctx.set_span(from, to);
                let r = sevenzip::run(ctx, exe, &a, Some(&cwd))?;
                for e in &r.errors {
                    ctx.msg(e.clone());
                }
                if !r.ok() {
                    ctx.set_span(0, 100);
                    return Err(OpError::Failed(r.error_text("Archiving failed")));
                }
                from = to;
            }
            ctx.set_span(0, 100);
        }
        other => return Err(OpError::Failed(format!("Cannot create archives of type {other}"))),
    }
    if s.test_after && volume == 0 && fmt != "sfx" {
        let mut opened = open(ctx, &archive)?;
        if opened.password.is_none() {
            opened.password = pw.clone();
        }
        if !test(ctx, &mut opened, &[])? {
            return Err(OpError::Failed("Errors were found while testing the new archive. Source files were not deleted.".into()));
        }
    }
    let wanted_time = match s.archive_time {
        1 => util::newest_mtime(&s.items.iter().map(|i| base.join(i)).collect::<Vec<_>>()),
        2 => original_time,
        _ => None,
    };
    if let (Some(t), 0) = (wanted_time, volume) {
        if let Err(e) = std::fs::File::options().write(true).open(&archive).and_then(|f| f.set_modified(t)) {
            ctx.msg(format!("Cannot set the archive time: {e}"));
        }
    }
    if s.delete_after {
        for it in &s.items {
            let p = base.join(it);
            if !trash(&p) {
                ctx.msg(format!("Cannot delete {}", p.display()));
            }
        }
    }
    Ok(())
}

static BACKUP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// When on, every change to an existing archive is preceded by a copy to "<name>.bak".
pub fn set_backup(on: bool) {
    BACKUP.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn backup_path(path: &Path) -> PathBuf {
    path.with_file_name(format!("{}.bak", util::file_name_of(path)))
}

fn backup_before_modify(path: &Path) -> OpResult<()> {
    if BACKUP.load(std::sync::atomic::Ordering::Relaxed) && path.is_file() {
        std::fs::copy(path, backup_path(path)).map_err(|e| OpError::Failed(format!("Cannot make a backup of {}: {e}", path.display())))?;
    }
    Ok(())
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ConvertSpec {
    pub format: String,
    pub level: usize,
    pub password: String,
    #[serde(rename = "encryptNames")]
    pub encrypt_names: bool,
    #[serde(rename = "deleteOriginal")]
    pub delete_original: bool,
}

/// Re-packs `src` into `spec.format` next to it. The new archive is tested before the original is
/// (optionally) moved to the trash. Returns the new archive's path.
pub fn convert(ctx: &Ctx, src: &Path, spec: &ConvertSpec) -> OpResult<PathBuf> {
    let ext = formats().into_iter().find(|f| f.id == spec.format && f.available).map(|f| f.ext).ok_or_else(|| OpError::Failed(format!("Cannot create {} archives", spec.format)))?;
    let mut arc = open(ctx, src)?;
    let dir = src.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    let out = util::unique_path(&dir.join(format!("{}{ext}", util::strip_archive_ext(&util::file_name_of(src)))));
    let tmp = util::new_temp_dir("convert");
    if let Err(e) = check_temp_space(&arc.index, &[], &tmp) {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(e);
    }
    let result = (|| -> OpResult<()> {
        extract_raw(ctx, &mut arc, &[], &tmp)?;
        let mut items: Vec<String> = std::fs::read_dir(&tmp)?.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        items.sort();
        if items.is_empty() {
            return Err(OpError::Failed(format!("{} is empty", util::file_name_of(src))));
        }
        add(
            ctx,
            &AddSpec {
                archive: out.to_string_lossy().to_string(),
                format: spec.format.clone(),
                level: spec.level,
                base_dir: tmp.to_string_lossy().to_string(),
                items,
                password: spec.password.clone(),
                encrypt_names: spec.encrypt_names,
                test_after: true,
                solid: spec.format == "7z",
                ..Default::default()
            },
        )
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    if let Err(e) = result {
        let _ = std::fs::remove_file(&out);
        return Err(e);
    }
    if spec.delete_original && !trash(src) {
        ctx.msg(format!("Cannot move {} to the trash", src.display()));
    }
    Ok(out)
}

/// Shell header of a self-extracting archive. Everything after the marker line is a tar.gz.
const SFX_HEADER: &str = r#"#!/bin/sh
# Self-extracting archive created by Koffer.
# Usage: sh NAME.sh [destination folder]
# Without a destination, files go to a folder named after this file, next to it.
set -e
me="$0"
name=$(basename "$me" .sh)
dest="${1:-$(dirname "$me")/$name}"
mkdir -p "$dest"
skip=$(awk '/^__KOFFER_PAYLOAD_BELOW__$/ { print NR + 1; exit 0 }' "$me")
tail -n +"$skip" "$me" | tar -xzf - -C "$dest"
echo "Extracted to $dest"
exit 0
__KOFFER_PAYLOAD_BELOW__
"#;

/// Builds `archive` as a POSIX shell script followed by a tar.gz payload, and makes it executable.
fn write_sfx(ctx: &Ctx, archive: &Path, base: &Path, items: &[String], prefix: &str, level: usize, excludes: &[String]) -> OpResult<()> {
    let payload = util::new_temp_dir("sfx").join("payload.tar.gz");
    tarfmt::write(
        ctx,
        &tarfmt::WriteSpec {
            archive: payload.clone(),
            comp: Comp::Gzip,
            level: level.max(1),
            base_dir: base.to_path_buf(),
            items: items.to_vec(),
            prefix: prefix.to_string(),
            deletes: vec![],
            renames: vec![],
            update: 0,
            excludes: excludes.to_vec(),
        },
    )?;
    let mut out = SFX_HEADER.as_bytes().to_vec();
    out.extend(std::fs::read(&payload)?);
    let _ = std::fs::remove_file(&payload);
    std::fs::write(archive, out)?;
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(archive, std::fs::Permissions::from_mode(0o755))?;
    Ok(())
}

/// Which archives can carry a comment Koffer is able to write.
pub fn comment_supported(path: &Path) -> bool {
    match format_id_for(path) {
        Some("zip") => !is_multivolume_name(path),
        Some("rar") => util::rar().is_some() && !is_multivolume_name(path),
        _ => false,
    }
}

/// Offset of a ZIP file's End Of Central Directory record (it holds the archive comment).
fn zip_eocd(f: &mut std::fs::File) -> OpResult<(u64, u64)> {
    use std::io::{Read, Seek, SeekFrom};
    let len = f.metadata()?.len();
    let tail = len.min(65535 + 22);
    f.seek(SeekFrom::Start(len - tail))?;
    let mut buf = vec![0u8; tail as usize];
    f.read_exact(&mut buf)?;
    // scan backwards for the signature whose comment length reaches exactly the end of file
    for i in (0..buf.len().saturating_sub(21)).rev() {
        if buf[i..i + 4] == [0x50, 0x4b, 0x05, 0x06] {
            let clen = u16::from_le_bytes([buf[i + 20], buf[i + 21]]) as usize;
            if i + 22 + clen == buf.len() {
                return Ok((len - tail + i as u64, len));
            }
        }
    }
    Err(OpError::Failed("This does not look like a ZIP archive (no end of central directory found).".into()))
}

/// Sets (or clears, with "") the archive comment. ZIP is edited in place; RAR uses `rar c`.
fn set_comment_inner(ctx: &Ctx, path: &Path, comment: &str) -> OpResult<()> {
    match format_id_for(path) {
        Some("zip") => {
            use std::io::{Seek, SeekFrom, Write};
            let bytes = comment.replace("\r\n", "\n").into_bytes();
            if bytes.len() > 65535 {
                return Err(OpError::Failed("ZIP comments can be at most 65,535 bytes.".into()));
            }
            let mut f = std::fs::OpenOptions::new().read(true).write(true).open(path)?;
            let (eocd, _) = zip_eocd(&mut f)?;
            f.set_len(eocd + 20)?;
            f.seek(SeekFrom::Start(eocd + 20))?;
            f.write_all(&(bytes.len() as u16).to_le_bytes())?;
            f.write_all(&bytes)?;
            f.sync_all()?;
            Ok(())
        }
        Some("rar") => {
            let exe = rar_exe()?;
            let file = util::new_temp_dir("comment").join("comment.txt");
            std::fs::write(&file, comment)?;
            let a = vec!["c".to_string(), "-y".into(), format!("-z{}", file.display()), "--".into(), path.to_string_lossy().to_string()];
            let r = sevenzip::run(ctx, exe, &a, None)?;
            if !r.ok() {
                return Err(OpError::Failed(r.error_text("Setting the comment failed")));
            }
            Ok(())
        }
        _ => Err(OpError::Failed("This archive format cannot store a comment. ZIP and RAR archives can.".into())),
    }
}

// ---------- volume sets ----------

/// Splits "name.7z.003" into ("name.7z.", 3, 3) and "name.part03.rar" into ("name.part", 3, 2) +
/// suffix ".rar". Returns (prefix, number, width, suffix).
fn volume_parts_of(name: &str) -> Option<(String, u32, usize, String)> {
    let lower = name.to_lowercase();
    if lower.ends_with(".rar") {
        let stem = &name[..name.len() - 4];
        let pos = stem.to_lowercase().rfind(".part")?;
        let digits = &stem[pos + 5..];
        if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
            return Some((stem[..pos + 5].to_string(), digits.parse().ok()?, digits.len(), name[name.len() - 4..].to_string()));
        }
        return None;
    }
    let dot = name.rfind('.')?;
    let digits = &name[dot + 1..];
    if digits.len() >= 3 && digits.chars().all(|c| c.is_ascii_digit()) && dot > 0 {
        return Some((name[..dot + 1].to_string(), digits.parse().ok()?, digits.len(), String::new()));
    }
    None
}

/// For any part of a volume set, the first part (if it exists); otherwise `path` itself.
pub fn first_volume(path: &Path) -> PathBuf {
    let name = util::file_name_of(path);
    if let Some((prefix, n, width, suffix)) = volume_parts_of(&name) {
        if n > 1 {
            let first = path.with_file_name(format!("{prefix}{:0width$}{suffix}", 1));
            if first.exists() {
                return first;
            }
        }
    }
    path.to_path_buf()
}

/// All existing parts of the set `path` belongs to, in order (just `path` for a single file).
pub fn volume_set(path: &Path) -> Vec<PathBuf> {
    let first = first_volume(path);
    let name = util::file_name_of(&first);
    let Some((prefix, _, width, suffix)) = volume_parts_of(&name) else { return vec![first] };
    let mut out = Vec::new();
    for n in 1.. {
        let p = first.with_file_name(format!("{prefix}{n:0width$}{suffix}"));
        if !p.exists() {
            break;
        }
        out.push(p);
    }
    if out.is_empty() {
        vec![first]
    } else {
        out
    }
}

/// Joins a raw split set (name.ext.001, .002, ...) into "name.ext" next to it (made unique).
pub fn join_volumes(ctx: &Ctx, path: &Path) -> OpResult<PathBuf> {
    use std::io::Write;
    let parts = volume_set(path);
    let first = util::file_name_of(&parts[0]);
    match volume_parts_of(&first) {
        Some((_, _, _, suffix)) if suffix.is_empty() && parts.len() > 1 => {}
        Some(_) if parts.len() > 1 => return Err(OpError::Failed("RAR volumes cannot be joined into one file, but Koffer opens and extracts them directly.".into())),
        _ => return Err(OpError::Failed("This is not part of a split archive (name.001, name.002, ...).".into())),
    }
    let out = util::unique_path(&parts[0].with_file_name(&first[..first.len() - 4]));
    let total: u64 = parts.iter().filter_map(|p| std::fs::metadata(p).ok()).map(|m| m.len()).sum();
    let mut done = 0u64;
    let result = (|| -> OpResult<()> {
        let mut w = std::io::BufWriter::new(std::fs::File::create(&out)?);
        let mut buf = vec![0u8; 1 << 20];
        for p in &parts {
            let mut f = std::fs::File::open(p)?;
            loop {
                ctx.checkpoint()?;
                let n = std::io::Read::read(&mut f, &mut buf)?;
                if n == 0 {
                    break;
                }
                w.write_all(&buf[..n])?;
                done += n as u64;
                ctx.progress_bytes(done, total, &util::file_name_of(p));
            }
        }
        w.flush()?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&out);
        return Err(e);
    }
    Ok(out)
}

/// Runs a change to an existing archive: optional .bak backup, then a one-step undo snapshot
/// that is committed when the change succeeds and dropped when it fails.
fn modify<T>(path: &Path, label: String, f: impl FnOnce() -> OpResult<T>) -> OpResult<T> {
    super::memarc::materialize(path)?;
    backup_before_modify(path)?;
    let snap = super::undo::snapshot(path, &label);
    let r = f();
    if snap {
        if r.is_ok() {
            super::undo::commit(path);
        } else {
            super::undo::discard();
        }
    }
    r
}

pub fn add(ctx: &Ctx, s: &AddSpec) -> OpResult<()> {
    let mut archive = PathBuf::from(&s.archive);
    if archive.is_relative() {
        archive = Path::new(&s.base_dir).join(archive);
    }
    super::memarc::materialize(&archive)?;
    // adding to an existing archive is a change that can be undone; creating one is not
    if !archive.is_file() || is_multivolume_name(&archive) {
        return add_inner(ctx, s);
    }
    let what = if s.items.len() == 1 { util::file_name_of(Path::new(&s.items[0])) } else { format!("{} items", s.items.len()) };
    modify(&archive, format!("Add {what} to {}", util::file_name_of(&archive)), || add_inner(ctx, s))
}

pub fn delete(ctx: &Ctx, arc: &mut Opened, paths: &[String]) -> OpResult<()> {
    if writer_for(&arc.path) == Tool::None {
        return delete_inner(ctx, arc, paths);
    }
    let what = if paths.len() == 1 { entry_name(&paths[0]) } else { format!("{} items", paths.len()) };
    let path = arc.path.clone();
    modify(&path, format!("Delete {what} from {}", util::file_name_of(&path)), || delete_inner(ctx, arc, paths))
}

pub fn rename(ctx: &Ctx, arc: &mut Opened, from: &str, to: &str) -> OpResult<()> {
    let pairs = [(normalize(from), normalize(to))];
    if writer_for(&arc.path) == Tool::None {
        return rename_inner(ctx, arc, &pairs);
    }
    let path = arc.path.clone();
    modify(&path, format!("Rename {} to {} in {}", entry_name(from), entry_name(to), util::file_name_of(&path)), || rename_inner(ctx, arc, &pairs))
}

/// Moves entries (files or folders) into the folder `dest` ("" = the top) of the same archive, in
/// one step that Undo reverts. Returns their new paths. Entries already in `dest` stay; moving a
/// folder into itself, or onto a name that exists in `dest`, is refused before anything changes.
pub fn move_entries(ctx: &Ctx, arc: &mut Opened, paths: &[String], dest: &str) -> OpResult<Vec<String>> {
    let dest = normalize(dest);
    if !dest.is_empty() && !arc.index.is_dir(&dest) {
        return Err(OpError::Failed(format!("\"{dest}\" is not a folder in the archive")));
    }
    let mut pairs = Vec::new();
    for p in paths {
        let from = normalize(p);
        if from.is_empty() || super::entry::parent(&from) == dest {
            continue;
        }
        if super::entry::is_under(&dest, &from) {
            return Err(OpError::Failed(format!("Cannot move \"{}\" into itself", entry_name(&from))));
        }
        let to = super::entry::join(&dest, super::entry::base(&from));
        if pairs.iter().any(|(_, t)| *t == to) {
            return Err(OpError::Failed(format!("Two items named \"{}\" cannot go into the same folder", entry_name(&from))));
        }
        pairs.push((from, to));
    }
    if pairs.is_empty() {
        return Ok(vec![]);
    }
    let moved = pairs.iter().map(|(_, t)| t.clone()).collect();
    if writer_for(&arc.path) == Tool::None {
        rename_inner(ctx, arc, &pairs)?;
        return Ok(moved);
    }
    let what = if pairs.len() == 1 { entry_name(&pairs[0].0) } else { format!("{} items", pairs.len()) };
    let to = if dest.is_empty() { "the top folder".to_string() } else { entry_name(&dest) };
    let path = arc.path.clone();
    modify(&path, format!("Move {what} to {to} in {}", util::file_name_of(&path)), || rename_inner(ctx, arc, &pairs))?;
    Ok(moved)
}

pub fn set_comment(ctx: &Ctx, path: &Path, comment: &str) -> OpResult<()> {
    if !comment_supported(path) && format_id_for(path) != Some("zip") {
        return set_comment_inner(ctx, path, comment);
    }
    modify(path, format!("Change the comment of {}", util::file_name_of(path)), || set_comment_inner(ctx, path, comment))
}

fn entry_name(p: &str) -> String {
    super::entry::base(&normalize(p)).to_string()
}

fn not_modifiable(arc: &Opened) -> OpError {
    let why = if format_id_for(&arc.path) == Some("rar") {
        "RAR archives can only be modified when the 'rar' command line tool is installed."
    } else {
        "This archive type cannot be modified."
    };
    OpError::Failed(why.into())
}

fn delete_inner(ctx: &Ctx, arc: &mut Opened, paths: &[String]) -> OpResult<()> {
    match writer_for(&arc.path) {
        Tool::Tar => {
            let comp = tarfmt::comp_for(&arc.path).unwrap_or(Comp::None);
            tarfmt::write(
                ctx,
                &tarfmt::WriteSpec {
                    archive: arc.path.clone(),
                    comp,
                    level: 3,
                    base_dir: PathBuf::new(),
                    items: vec![],
                    prefix: String::new(),
                    deletes: paths.to_vec(),
                    renames: vec![],
                    update: 0,
                    excludes: vec![],
                },
            )
        }
        Tool::SevenZip => {
            let exe = seven()?.to_path_buf();
            // also list children explicitly so folders go away completely
            let mut all: Vec<String> = arc.index.under(paths).filter(|e| !e.synthetic).map(|e| e.path.clone()).collect();
            all.sort();
            all.dedup();
            let list = write_list(&all)?;
            let archive = arc.path.to_string_lossy().to_string();
            let r = run_with_password(ctx, arc, false, |pw| {
                let mut a = vec!["d".to_string(), "-spd".into()];
                a.extend(common_args());
                a.extend(pw_arg(pw));
                a.push(archive.clone());
                a.push(format!("@{}", list.display()));
                (exe.clone(), a, None)
            })?;
            if !r.ok() {
                return Err(OpError::Failed(r.error_text("Delete failed")));
            }
            Ok(())
        }
        Tool::Rar => {
            let exe = rar_exe()?;
            let mut a = vec!["d".to_string(), "-y".into(), "-idc".into()];
            a.extend(arc.password.as_ref().map(|p| format!("-p{p}")));
            a.push("--".into());
            a.push(arc.path.to_string_lossy().to_string());
            for p in paths {
                a.push(p.clone());
                if arc.index.is_dir(p) {
                    a.push(format!("{p}/*"));
                }
            }
            let r = sevenzip::run(ctx, exe, &a, None)?;
            if !r.ok() {
                return Err(OpError::Failed(r.error_text("Delete failed")));
            }
            Ok(())
        }
        Tool::None => Err(not_modifiable(arc)),
    }
}

/// Renames entries in place: each (from, to) pair moves an entry, and everything under it when it
/// is a folder, to a new path.
fn rename_inner(ctx: &Ctx, arc: &mut Opened, pairs: &[(String, String)]) -> OpResult<()> {
    for (_, to) in pairs {
        if arc.index.get(to).is_some() {
            return Err(OpError::Failed(format!("\"{to}\" already exists in the archive")));
        }
    }
    match writer_for(&arc.path) {
        Tool::Tar => {
            let comp = tarfmt::comp_for(&arc.path).unwrap_or(Comp::None);
            tarfmt::write(
                ctx,
                &tarfmt::WriteSpec {
                    archive: arc.path.clone(),
                    comp,
                    level: 3,
                    base_dir: PathBuf::new(),
                    items: vec![],
                    prefix: String::new(),
                    deletes: vec![],
                    renames: pairs.to_vec(),
                    update: 0,
                    excludes: vec![],
                },
            )
        }
        Tool::SevenZip => {
            let exe = seven()?.to_path_buf();
            // 7-Zip renames each item explicitly: a folder and everything under it
            let mut args = Vec::new();
            for (from, to) in pairs {
                for e in arc.index.under(std::slice::from_ref(from)).filter(|e| !e.synthetic) {
                    args.push(e.path.clone());
                    args.push(format!("{to}{}", &e.path[from.len()..]));
                }
            }
            if args.is_empty() {
                return Err(OpError::Failed("Nothing to rename".into()));
            }
            let archive = arc.path.to_string_lossy().to_string();
            let r = run_with_password(ctx, arc, false, |pw| {
                let mut a = vec!["rn".to_string()];
                a.extend(common_args());
                a.extend(pw_arg(pw));
                a.push(archive.clone());
                a.extend(args.iter().cloned());
                (exe.clone(), a, None)
            })?;
            if !r.ok() {
                return Err(OpError::Failed(r.error_text("Rename failed")));
            }
            Ok(())
        }
        Tool::Rar => {
            let exe = rar_exe()?;
            let mut a = vec!["rn".to_string(), "-y".into(), "-idc".into()];
            a.extend(arc.password.as_ref().map(|p| format!("-p{p}")));
            a.push("--".into());
            a.push(arc.path.to_string_lossy().to_string());
            for (from, to) in pairs {
                a.push(from.clone());
                a.push(to.clone());
            }
            let r = sevenzip::run(ctx, exe, &a, None)?;
            if !r.ok() {
                return Err(OpError::Failed(r.error_text("Rename failed")));
            }
            Ok(())
        }
        Tool::None => Err(not_modifiable(arc)),
    }
}

fn par2_exe() -> OpResult<&'static Path> {
    util::par2().ok_or_else(|| OpError::Failed("PAR2 recovery needs the par2 tool. Install it with: sudo pacman -S par2cmdline".into()))
}

/// `<file>.par2` next to the file.
pub fn par2_index(path: &Path) -> PathBuf {
    path.with_file_name(format!("{}.par2", util::file_name_of(path)))
}

/// Creates PAR2 recovery files for any file: `<name>.par2` plus one recovery volume holding
/// `redundancy` percent of extra data. Returns the index file's path.
pub fn protect(ctx: &Ctx, path: &Path, redundancy: u32) -> OpResult<PathBuf> {
    let exe = par2_exe()?;
    let dir = path.parent().unwrap_or(Path::new("."));
    let name = util::file_name_of(path);
    let a = vec!["create".to_string(), format!("-r{}", redundancy.clamp(1, 100)), "-n1".into(), "--".into(), format!("{name}.par2"), name];
    let r = sevenzip::run(ctx, exe, &a, Some(dir))?;
    if r.code != 0 {
        return Err(OpError::Failed(r.error_text("Creating recovery files failed")));
    }
    Ok(par2_index(path))
}

/// Repairs an archive: with its PAR2 recovery files when present (any format), otherwise RAR's
/// own recovery record through the rar tool. RAR writes "rebuilt.<name>" / "fixed.<name>".
pub fn repair(ctx: &Ctx, path: &Path) -> OpResult<String> {
    let index = par2_index(path);
    if index.exists() {
        let exe = par2_exe()?;
        let dir = path.parent().unwrap_or(Path::new("."));
        let a = vec!["repair".to_string(), "--".into(), util::file_name_of(&index)];
        let r = sevenzip::run(ctx, exe, &a, Some(dir))?;
        if r.code != 0 {
            return Err(OpError::Failed(r.error_text("Repair with recovery files failed")));
        }
        return Ok(r.text);
    }
    if format_id_for(path) != Some("rar") {
        return Err(OpError::Failed("No recovery files found for this archive. Use Tools > Protect with recovery files (PAR2) first.".into()));
    }
    let exe = rar_exe()?;
    let dir = path.parent().unwrap_or(Path::new("."));
    let a = vec!["r".to_string(), "-y".into(), "--".into(), path.to_string_lossy().to_string()];
    let r = sevenzip::run(ctx, exe, &a, Some(dir))?;
    if !r.ok() {
        return Err(OpError::Failed(r.error_text("Repair failed")));
    }
    Ok(r.text)
}

/// Archive-internal search used by Find: names matching `masks` under `dir`.
pub fn find_in_index(index: &Index, dir: &str, masks: &[String], recurse: bool) -> Vec<String> {
    index
        .entries
        .iter()
        .filter(|e| is_under(&e.path, dir) && e.path != dir)
        .filter(|e| recurse || super::entry::parent(&e.path) == dir)
        .filter(|e| util::any_wildcard(masks, super::entry::base(&e.path)))
        .map(|e| e.path.clone())
        .collect()
}
