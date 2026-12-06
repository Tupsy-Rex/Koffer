//! Small shared helpers: formatting, executable lookup, names, wildcards, temp dirs.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;

/// 3000000 -> "3,000,000"
pub fn group(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Human readable size, e.g. "2.86 MB".
pub fn human(n: u64) -> String {
    const UNITS: [&str; 5] = ["bytes", "KB", "MB", "GB", "TB"];
    if n < 1024 {
        return format!("{} bytes", group(n));
    }
    let mut v = n as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if v < 10.0 {
        format!("{:.2} {}", v, UNITS[u])
    } else {
        format!("{:.1} {}", v, UNITS[u])
    }
}

/// Unix seconds -> local "YYYY-MM-DD HH:MM".
pub fn fmt_time(secs: Option<i64>) -> String {
    use chrono::{Local, TimeZone};
    match secs.and_then(|s| Local.timestamp_opt(s, 0).single()) {
        Some(dt) => dt.format("%Y-%m-%d %H:%M").to_string(),
        None => String::new(),
    }
}

pub fn fmt_time_long(secs: Option<i64>) -> String {
    use chrono::{Local, TimeZone};
    match secs.and_then(|s| Local.timestamp_opt(s, 0).single()) {
        Some(dt) => dt.format("%Y-%m-%d %H:%M:%S").to_string(),
        None => String::new(),
    }
}

pub fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let p = dir.join(name);
        if let Ok(md) = std::fs::metadata(&p) {
            use std::os::unix::fs::PermissionsExt;
            if md.is_file() && md.permissions().mode() & 0o111 != 0 {
                return Some(p);
            }
        }
    }
    None
}

pub fn seven_zip() -> Option<&'static Path> {
    static P: OnceLock<Option<PathBuf>> = OnceLock::new();
    P.get_or_init(|| ["7z", "7zz", "7za"].iter().find_map(|n| which(n))).as_deref()
}

pub fn rar() -> Option<&'static Path> {
    static P: OnceLock<Option<PathBuf>> = OnceLock::new();
    P.get_or_init(|| which("rar")).as_deref()
}

pub fn par2() -> Option<&'static Path> {
    static P: OnceLock<Option<PathBuf>> = OnceLock::new();
    P.get_or_init(|| which("par2")).as_deref()
}

const COMPOUND: &[&str] = &[
    ".tar.gz", ".tar.bz2", ".tar.xz", ".tar.zst", ".tar.lz4", ".tar.lzma", ".tar.lz", ".tar.z",
];
const SIMPLE: &[&str] = &[
    ".tgz", ".tbz2", ".tbz", ".txz", ".tzst", ".7z", ".zip", ".rar", ".tar", ".gz", ".bz2", ".xz", ".zst",
    ".cab", ".iso", ".jar", ".wim", ".cpio", ".arj", ".lzh", ".lha", ".z", ".lzma", ".001", ".apk", ".war",
    ".xpi", ".deb", ".rpm", ".dmg", ".vhd", ".squashfs",
];

/// "photos.tar.gz" -> "photos", "a.part1.rar" -> "a", "b.7z.001" -> "b".
pub fn strip_archive_ext(name: &str) -> String {
    let lower = name.to_lowercase();
    // multi-volume RAR: name.partN.rar
    if lower.ends_with(".rar") {
        if let Some(pos) = lower[..lower.len() - 4].rfind(".part") {
            let num = &lower[pos + 5..lower.len() - 4];
            if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) && pos > 0 {
                return name[..pos].to_string();
            }
        }
    }
    // name.7z.001 / name.zip.001
    if lower.len() > 4 && lower.as_bytes()[lower.len() - 4] == b'.' && lower[lower.len() - 3..].chars().all(|c| c.is_ascii_digit()) {
        let rest = &name[..name.len() - 4];
        let rl = rest.to_lowercase();
        for e in [".7z", ".zip", ".tar"] {
            if rl.ends_with(e) && rest.len() > e.len() {
                return rest[..rest.len() - e.len()].to_string();
            }
        }
    }
    for e in COMPOUND.iter().chain(SIMPLE.iter()) {
        if lower.ends_with(e) && name.len() > e.len() {
            return name[..name.len() - e.len()].to_string();
        }
    }
    name.to_string()
}

/// True if the file name has an extension we open as an archive on double-click.
pub fn looks_like_archive(name: &str) -> bool {
    let lower = name.to_lowercase();
    if COMPOUND.iter().any(|e| lower.ends_with(e)) {
        return true;
    }
    if lower.ends_with(".rar") || lower.ends_with(".r00") {
        return true;
    }
    if lower.len() > 4 && lower.ends_with(".001") {
        return true;
    }
    const OPEN: &[&str] = &[
        ".tgz", ".tbz2", ".tbz", ".txz", ".tzst", ".7z", ".zip", ".tar", ".gz", ".bz2", ".xz", ".zst", ".cab",
        ".iso", ".jar", ".wim", ".cpio", ".arj", ".lzh", ".lha", ".z", ".lzma", ".apk", ".war", ".xpi", ".deb",
        ".rpm", ".squashfs",
        // disk images, installers and app packages: containers people open to look inside
        ".img", ".dmg", ".vhd", ".vhdx", ".vmdk", ".vdi", ".qcow", ".qcow2", ".swm", ".esd", ".msi", ".msp", ".msm",
        ".udf", ".xar", ".chm", ".cramfs", ".ipa", ".appx", ".appxbundle", ".msix", ".msixbundle", ".xapk", ".apks",
        ".nupkg", ".whl", ".vsix", ".ova", ".udeb", ".arc",
    ];
    OPEN.iter().any(|e| lower.ends_with(e))
}

/// Like `looks_like_archive`, and also recognizes FreeArc data in ".bin" files (game repack
/// parts) by its signature.
pub fn is_archive_file(path: &Path) -> bool {
    let name = file_name_of(path);
    looks_like_archive(&name) || (name.to_lowercase().ends_with(".bin") && super::freearc::is_freearc(path))
}

/// Files that are archives inside but normally opened another way (programs, documents, comics,
/// AppImages): double-click runs or shows them; the tree arrow and "Open inside" browse them.
pub fn openable_inside(name: &str) -> bool {
    const INSIDE: &[&str] = &[
        ".exe", ".dll", ".sys", ".docx", ".docm", ".dotx", ".xlsx", ".xlsm", ".pptx", ".pptm", ".odt", ".ods", ".odp",
        ".odg", ".odf", ".ott", ".epub", ".doc", ".xls", ".ppt", ".appimage", ".cbz", ".cbr", ".cb7", ".kmz", ".3mf",
        ".ora", ".kra", ".xps", ".oxps", ".vsdx", ".pages", ".key", ".numbers", ".sketch", ".xmind",
    ];
    let lower = name.to_lowercase();
    looks_like_archive(name) || INSIDE.iter().any(|e| lower.ends_with(e))
}

/// "dir/name.ext" -> "dir/name(1).ext" when the path already exists.
pub fn unique_path(p: &Path) -> PathBuf {
    if std::fs::symlink_metadata(p).is_err() {
        return p.to_path_buf();
    }
    let dir = p.parent().unwrap_or(Path::new("."));
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let is_dir = p.is_dir();
    let (stem, ext) = match name.rfind('.') {
        Some(d) if d > 0 && !is_dir => (name[..d].to_string(), name[d..].to_string()),
        _ => (name.clone(), String::new()),
    };
    for i in 1.. {
        let cand = dir.join(format!("{stem}({i}){ext}"));
        if std::fs::symlink_metadata(&cand).is_err() {
            return cand;
        }
    }
    unreachable!()
}

/// Case-insensitive wildcard match with `*` and `?`. "*.*" matches everything.
pub fn wildcard(mask: &str, name: &str) -> bool {
    let mask = if mask == "*.*" { "*" } else { mask };
    let m: Vec<char> = mask.to_lowercase().chars().collect();
    let n: Vec<char> = name.to_lowercase().chars().collect();
    let (mut mi, mut ni) = (0usize, 0usize);
    let (mut star, mut mark) = (None::<usize>, 0usize);
    while ni < n.len() {
        if mi < m.len() && (m[mi] == '?' || m[mi] == n[ni]) {
            mi += 1;
            ni += 1;
        } else if mi < m.len() && m[mi] == '*' {
            star = Some(mi);
            mi += 1;
            mark = ni;
        } else if let Some(s) = star {
            mi = s + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    while mi < m.len() && m[mi] == '*' {
        mi += 1;
    }
    mi == m.len()
}

pub fn any_wildcard(masks: &[String], name: &str) -> bool {
    masks.iter().any(|m| wildcard(m, name))
}

/// "*.txt; *.log\n*.tmp" -> ["*.txt", "*.log", "*.tmp"]
pub fn split_masks(s: &str) -> Vec<String> {
    s.split([';', '\n', ','])
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

/// "700M", "4092M - FAT32", "1,457,664", "100k" -> bytes (decimal units, like WinRAR presets).
pub fn parse_volume(s: &str) -> u64 {
    let s = s.trim();
    let num: String = s.chars().take_while(|c| c.is_ascii_digit() || *c == ',' || *c == '.').filter(|c| *c != ',').collect();
    let rest = s[s.chars().take_while(|c| c.is_ascii_digit() || *c == ',' || *c == '.').map(|c| c.len_utf8()).sum::<usize>()..].trim_start();
    let v: f64 = num.parse().unwrap_or(0.0);
    let mul = match rest.chars().next().map(|c| c.to_ascii_lowercase()) {
        Some('k') => 1000.0,
        Some('m') => 1_000_000.0,
        Some('g') => 1_000_000_000.0,
        _ => 1.0,
    };
    (v * mul) as u64
}

/// Where temporary copies go (archives opened from inside archives, viewed or dragged files, ...).
/// Always on disk under the cache folder, never in $XDG_RUNTIME_DIR: that is a small RAM-backed
/// folder, and filling it breaks the whole desktop session (apps can no longer be started).
pub fn temp_base() -> PathBuf {
    if cfg!(test) {
        return std::env::temp_dir();
    }
    temp_base_for(std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from), &PathBuf::from(std::env::var_os("HOME").unwrap_or_default()))
}

fn temp_base_for(cache_home: Option<PathBuf>, home: &Path) -> PathBuf {
    cache_home.unwrap_or_else(|| home.join(".cache")).join("koffer").join("tmp")
}

pub fn temp_root() -> &'static Path {
    static P: OnceLock<PathBuf> = OnceLock::new();
    P.get_or_init(|| {
        let p = temp_base().join(format!("koffer-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&p);
        p
    })
}

pub fn new_temp_dir(tag: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let p = temp_root().join(format!("{tag}-{}", N.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::create_dir_all(&p);
    p
}

pub fn cleanup_temp() {
    if let Some(p) = Some(temp_root()) {
        let _ = std::fs::remove_dir_all(p);
    }
}

/// Newest modification time of any file under `paths` (folders are walked; symlinks skipped).
pub fn newest_mtime(paths: &[PathBuf]) -> Option<std::time::SystemTime> {
    fn walk(p: &Path, best: &mut Option<std::time::SystemTime>) {
        let Ok(md) = std::fs::symlink_metadata(p) else { return };
        if md.is_dir() {
            if let Ok(rd) = std::fs::read_dir(p) {
                for e in rd.flatten() {
                    walk(&e.path(), best);
                }
            }
        } else if md.is_file() {
            if let Ok(t) = md.modified() {
                if best.map(|b| t > b).unwrap_or(true) {
                    *best = Some(t);
                }
            }
        }
    }
    let mut best = None;
    for p in paths {
        walk(p, &mut best);
    }
    best
}

/// Bytes available to unprivileged users on the filesystem holding `p`.
pub fn free_space(p: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(p.as_os_str().as_bytes()).ok()?;
    // SAFETY: statvfs only writes into the zeroed struct we pass.
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return None;
    }
    Some(s.f_bavail as u64 * s.f_frsize as u64)
}

/// Errors with a readable message when `needed` bytes will not fit in `dir`.
pub fn check_space(needed: u64, dir: &Path) -> Result<(), String> {
    match free_space(dir) {
        Some(avail) if needed > avail => Err(format!(
            "Not enough free space in {}: {} needed, {} available.",
            dir.display(),
            human(needed),
            human(avail)
        )),
        _ => Ok(()),
    }
}

/// Memory the system can still hand out, from /proc/meminfo.
pub fn available_memory() -> Option<u64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = info.lines().find(|l| l.starts_with("MemAvailable:"))?;
    let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb * 1024)
}

pub fn file_name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.to_string_lossy().to_string())
}

pub fn mtime_of(md: &std::fs::Metadata) -> Option<i64> {
    use std::os::unix::fs::MetadataExt;
    Some(md.mtime())
}

// ---------- crash hygiene: registry of in-flight temp paths ----------

static REG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn registry_path() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache"));
    base.join("koffer").join("pending.txt")
}

/// Only paths Koffer itself creates may ever be cleaned up.
fn is_ours(p: &Path) -> bool {
    let n = file_name_of(p);
    // "qrar" is Koffer's former name: leftovers of old runs are cleaned up too
    ["koffer", "qrar"].iter().any(|app| n.starts_with(&format!(".{app}-extract-")) || (n.starts_with('.') && n.contains(&format!(".{app}-")) && n.ends_with(".tmp")))
}

fn pid_alive(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

fn edit_registry(reg: &Path, f: impl FnOnce(Vec<(u32, PathBuf)>) -> Vec<(u32, PathBuf)>) {
    let _g = REG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let lines: Vec<(u32, PathBuf)> = std::fs::read_to_string(reg)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let (pid, path) = l.split_once('\t')?;
            Some((pid.parse().ok()?, PathBuf::from(path)))
        })
        .collect();
    let out = f(lines);
    if let Some(d) = reg.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let text: String = out.iter().map(|(pid, p)| format!("{pid}\t{}\n", p.display())).collect();
    let _ = std::fs::write(reg, text);
}

/// Records a staging folder or temp file so it can be removed if Koffer is killed.
pub fn register_temp(p: &Path) {
    let pid = std::process::id();
    let p = p.to_path_buf();
    edit_registry(&registry_path(), move |mut v| {
        v.push((pid, p));
        v
    });
}

pub fn unregister_temp(p: &Path) {
    let p = p.to_path_buf();
    edit_registry(&registry_path(), move |v| v.into_iter().filter(|(_, q)| *q != p).collect());
}

fn cleanup_registry(reg: &Path) -> usize {
    let mut removed = 0;
    edit_registry(reg, |v| {
        v.into_iter()
            .filter(|(pid, p)| {
                if pid_alive(*pid) {
                    return true;
                }
                if is_ours(p) {
                    let ok = if p.is_dir() { std::fs::remove_dir_all(p).is_ok() } else { std::fs::remove_file(p).is_ok() };
                    if ok {
                        removed += 1;
                    }
                }
                false
            })
            .collect()
    });
    removed
}

fn cleanup_temp_roots(dir: &Path) -> usize {
    let mut removed = 0;
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if let Some(pid) = name.strip_prefix("koffer-").or_else(|| name.strip_prefix("qrar-")).and_then(|n| n.parse::<u32>().ok()) {
                if pid != std::process::id() && !pid_alive(pid) && e.path().is_dir() && std::fs::remove_dir_all(e.path()).is_ok() {
                    removed += 1;
                }
            }
        }
    }
    removed
}

/// Moves data from Koffer's former name (QRAR) to its own folders, once: ~/.config/qrar,
/// ~/.local/state/qrar and ~/.cache/qrar become .../koffer, and qrar.log becomes koffer.log.
/// Existing koffer folders are never overwritten. Returns what was moved.
pub fn migrate_legacy() -> Vec<String> {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let base = |var: &str, fallback: &str| std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| home.join(fallback));
    migrate_legacy_in(&base("XDG_CONFIG_HOME", ".config"), &base("XDG_STATE_HOME", ".local/state"), &base("XDG_CACHE_HOME", ".cache"))
}

pub fn migrate_legacy_in(config: &Path, state: &Path, cache: &Path) -> Vec<String> {
    let mut moved = Vec::new();
    for b in [config, state, cache] {
        let (old, new) = (b.join("qrar"), b.join("koffer"));
        if old.is_dir() && !new.exists() && std::fs::rename(&old, &new).is_ok() {
            moved.push(format!("{} -> {}", old.display(), new.display()));
        }
    }
    let logs = state.join("koffer");
    for (old, new) in [("qrar.log", "koffer.log"), ("qrar.log.1", "koffer.log.1")] {
        if logs.join(old).is_file() && !logs.join(new).exists() && std::fs::rename(logs.join(old), logs.join(new)).is_ok() {
            moved.push(format!("{old} -> {new}"));
        }
    }
    moved
}

/// Removes leftovers of Koffer processes that no longer run. Returns how many were removed.
pub fn cleanup_stale() -> usize {
    let mut n = cleanup_registry(&registry_path()) + cleanup_temp_roots(&temp_base());
    // older versions kept temporary copies in the runtime folder
    if let Some(rt) = std::env::var_os("XDG_RUNTIME_DIR") {
        n += cleanup_temp_roots(Path::new(&rt));
    }
    n + cleanup_temp_roots(&std::env::temp_dir())
}

/// Extensions of files that are already compressed: recompressing them costs time and saves
/// next to nothing (media, archives, office documents, packages).
const PRECOMPRESSED_EXT: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "webp", "heic", "heif", "avif", "jxl", "mp4", "m4v", "mkv", "webm", "mov", "avi",
    "wmv", "flv", "mp3", "m4a", "aac", "ogg", "oga", "opus", "flac", "wma", "zip", "7z", "rar", "gz", "tgz", "bz2",
    "tbz2", "xz", "txz", "zst", "tzst", "lz4", "lzma", "lz", "cab", "jar", "apk", "docx", "xlsx", "pptx", "odt", "ods",
    "odp", "epub", "deb", "rpm", "appimage", "squashfs", "snap", "flatpak", "arc", "zpaq",
];

/// Whether a file is already compressed, from its name or, failing that, its first bytes
/// (`head`: at least the first 16 bytes when the file is that long).
pub fn is_precompressed(name: &str, head: &[u8]) -> bool {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    if PRECOMPRESSED_EXT.contains(&ext.as_str()) {
        return true;
    }
    let starts = |m: &[u8]| head.starts_with(m);
    starts(b"\xFF\xD8\xFF") // JPEG
        || starts(b"\x89PNG\r\n\x1A\n")
        || starts(b"GIF8")
        || starts(b"PK\x03\x04") // ZIP and everything built on it
        || starts(b"7z\xBC\xAF\x27\x1C")
        || starts(b"Rar!\x1A\x07")
        || starts(b"\x1F\x8B") // gzip
        || starts(b"BZh")
        || starts(b"\xFD7zXZ\x00")
        || starts(b"\x28\xB5\x2F\xFD") // zstd
        || starts(b"\x04\x22\x4D\x18") // lz4
        || starts(b"\x1A\x45\xDF\xA3") // Matroska / WebM
        || starts(b"OggS")
        || starts(b"fLaC")
        || starts(b"ID3")
        || (head.len() >= 12 && &head[4..8] == b"ftyp") // MP4, MOV, HEIC, AVIF
        || (head.len() >= 12 && starts(b"RIFF") && (&head[8..12] == b"WEBP" || &head[8..12] == b"AVI "))
}

/// `is_precompressed` for a file on disk; unreadable files count as compressible.
pub fn file_is_precompressed(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 16];
    let n = std::fs::File::open(path).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
    is_precompressed(&file_name_of(path), &head[..n])
}

/// Standard base64 with padding (for data: URLs).
pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            out.push(if i <= c.len() { T[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xff, 0xfe, 0x00]), "//4A");
    }

    #[test]
    fn grouping() {
        assert_eq!(group(0), "0");
        assert_eq!(group(999), "999");
        assert_eq!(group(1000), "1,000");
        assert_eq!(group(3000000), "3,000,000");
    }
    #[test]
    fn strip() {
        assert_eq!(strip_archive_ext("a.tar.gz"), "a");
        assert_eq!(strip_archive_ext("a.part01.rar"), "a");
        assert_eq!(strip_archive_ext("b.7z.001"), "b");
        assert_eq!(strip_archive_ext("c.zip"), "c");
        assert_eq!(strip_archive_ext("noext"), "noext");
    }
    #[test]
    fn wild() {
        assert!(wildcard("*.txt", "A.TXT"));
        assert!(wildcard("*.*", "noext"));
        assert!(wildcard("a?c*", "abcdef"));
        assert!(!wildcard("*.txt", "a.txt.bak"));
    }
    #[test]
    fn volume() {
        assert_eq!(parse_volume("700M - CD"), 700_000_000);
        assert_eq!(parse_volume("1,457,664"), 1_457_664);
        assert_eq!(parse_volume("100k"), 100_000);
    }

    #[test]
    fn stale_cleanup() {
        let base = new_temp_dir("hygiene");
        let reg = base.join("pending.txt");
        let dead = 999_999_999u32; // above pid_max, never alive
        let staging = base.join(".koffer-extract-1-0");
        let tmpfile = base.join(".a.tar.gz.koffer-1.tmp");
        let foreign = base.join("not-ours");
        let alive = base.join(".koffer-extract-2-0");
        for d in [&staging, &foreign, &alive] {
            std::fs::create_dir_all(d.join("x")).unwrap();
        }
        std::fs::write(&tmpfile, "x").unwrap();
        let me = std::process::id();
        std::fs::write(
            &reg,
            format!("{dead}\t{}\n{dead}\t{}\n{dead}\t{}\n{me}\t{}\n", staging.display(), tmpfile.display(), foreign.display(), alive.display()),
        )
        .unwrap();
        assert_eq!(cleanup_registry(&reg), 2);
        assert!(!staging.exists() && !tmpfile.exists());
        assert!(foreign.exists(), "never touch paths that are not ours");
        assert!(alive.exists(), "never touch a running process's files");
        let left = std::fs::read_to_string(&reg).unwrap();
        assert_eq!(left.lines().count(), 1);
        // stale koffer-<pid> temp roots
        std::fs::create_dir_all(base.join(format!("koffer-{dead}")).join("y")).unwrap();
        std::fs::create_dir_all(base.join("koffer-notapid")).unwrap();
        assert_eq!(cleanup_temp_roots(&base), 1);
        assert!(base.join("koffer-notapid").exists());
    }

    #[test]
    fn migrates_from_the_former_name_once() {
        let d = new_temp_dir("migrate");
        let (config, state, cache) = (d.join("config"), d.join("state"), d.join("cache"));
        std::fs::create_dir_all(config.join("qrar")).unwrap();
        std::fs::write(config.join("qrar/settings.json"), r#"{"favorites":[1]}"#).unwrap();
        std::fs::create_dir_all(state.join("qrar")).unwrap();
        std::fs::write(state.join("qrar/qrar.log"), "old log").unwrap();
        std::fs::create_dir_all(cache.join("koffer")).unwrap(); // already migrated: left alone
        std::fs::create_dir_all(cache.join("qrar")).unwrap();
        let moved = migrate_legacy_in(&config, &state, &cache);
        assert_eq!(std::fs::read_to_string(config.join("koffer/settings.json")).unwrap(), r#"{"favorites":[1]}"#);
        assert_eq!(std::fs::read_to_string(state.join("koffer/koffer.log")).unwrap(), "old log");
        assert!(cache.join("qrar").exists(), "an existing koffer folder is never overwritten");
        assert_eq!(moved.len(), 3, "{moved:?}");
        assert!(migrate_legacy_in(&config, &state, &cache).is_empty(), "second run does nothing");
        // leftovers of old QRAR runs are still recognized
        assert!(is_ours(Path::new("/x/.qrar-extract-12-0")) && is_ours(Path::new("/x/.a.tar.gz.qrar-9.tmp")));
    }

    #[test]
    fn temporary_copies_live_on_disk_not_in_the_runtime_folder() {
        let home = Path::new("/home/someone");
        assert_eq!(temp_base_for(None, home), Path::new("/home/someone/.cache/koffer/tmp"));
        assert_eq!(temp_base_for(Some(PathBuf::from("/data/cache")), home), Path::new("/data/cache/koffer/tmp"));
        if let Some(rt) = std::env::var_os("XDG_RUNTIME_DIR") {
            assert!(!temp_base_for(None, home).starts_with(rt));
        }
    }
}


