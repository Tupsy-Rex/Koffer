//! Desktop integration in plain Rust: file types from the shared MIME database, the trash, sizes in
//! the user's locale, and the D-Bus services Koffer talks to (notifications, Plasma's job tracker,
//! KWallet, and drag-out extraction the way Ark does it).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use zbus::blocking::Connection;
use zbus::message::{Flags, Message};
use zbus::zvariant::{OwnedObjectPath, Value};

// ---------- sizes ----------

/// "13.9 GiB": a size the way Dolphin shows it, with the locale's decimal and group separators.
pub fn format_size(bytes: u64) -> String {
    let (point, group) = separators();
    if bytes < 1024 {
        return format!("{} bytes", grouped(bytes, &group));
    }
    const UNITS: [&str; 6] = ["KiB", "MiB", "GiB", "TiB", "PiB", "EiB"];
    let power = ((63 - bytes.leading_zeros()) / 10).clamp(1, 6) as usize;
    let value = bytes as f64 / (1u64 << (10 * power)) as f64;
    let text = format!("{value:.1}");
    let (int, frac) = text.split_once('.').unwrap_or((&text, "0"));
    format!("{}{point}{frac} {}", grouped(int.parse().unwrap_or(0), &group), UNITS[power - 1])
}

fn grouped(n: u64, sep: &str) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push_str(sep);
        }
        out.push(c);
    }
    out
}

/// Decimal point and thousands separator of the numeric locale (Qt sets the C locale from the
/// environment when the application starts).
fn separators() -> (String, String) {
    // SAFETY: localeconv returns a pointer to static data, read right away.
    unsafe {
        let lc = libc::localeconv();
        if lc.is_null() {
            return (".".into(), ",".into());
        }
        let read = |p: *const libc::c_char, fallback: &str| {
            if p.is_null() || *p == 0 {
                fallback.to_string()
            } else {
                std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        };
        let point = read((*lc).decimal_point, ".");
        let group = read((*lc).thousands_sep, if point == "," { "." } else { "," });
        (point, group)
    }
}

// ---------- trash ----------

/// Moves a path to the desktop trash (freedesktop spec). False on failure.
pub fn move_to_trash(path: &str) -> bool {
    trash::delete(path).is_ok()
}

// ---------- clipboard ----------

/// Puts files on the system clipboard (text/uri-list), the way file managers copy them. Text goes
/// through Qt's clipboard in QML; Qt's file-list clipboard API takes enums cxx cannot bind.
pub fn set_clipboard_files(paths: &[PathBuf]) -> bool {
    // kept for the whole run: on Linux the clipboard is served from this object
    static CLIPBOARD: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);
    let mut guard = CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = arboard::Clipboard::new().ok();
    }
    guard.as_mut().is_some_and(|c| c.set().file_list(paths).is_ok())
}

// ---------- file types (shared-mime-info) ----------

struct Glob {
    weight: u32,
    mime: String,
    pattern: String,
    case_sensitive: bool,
}

struct MimeDb {
    // "*.ext" patterns by lower-case extension (which may hold dots: "tar.gz")
    suffixes: HashMap<String, Vec<usize>>,
    // literal names and patterns with other wildcards
    others: Vec<usize>,
    globs: Vec<Glob>,
    icons: HashMap<String, String>,
    generic: HashMap<String, String>,
    dirs: Vec<PathBuf>,
}

fn data_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
    let system = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    home.into_iter().chain(system.split(':').filter(|s| !s.is_empty()).map(PathBuf::from)).collect()
}

fn mime_db() -> &'static MimeDb {
    static DB: OnceLock<MimeDb> = OnceLock::new();
    DB.get_or_init(|| {
        let dirs: Vec<PathBuf> = data_dirs().into_iter().map(|d| d.join("mime")).filter(|d| d.is_dir()).collect();
        let mut db = MimeDb { suffixes: HashMap::new(), others: vec![], globs: vec![], icons: HashMap::new(), generic: HashMap::new(), dirs: dirs.clone() };
        // later (system) folders first, so the user's own entries override them
        for dir in dirs.iter().rev() {
            for (file, map) in [("icons", &mut db.icons), ("generic-icons", &mut db.generic)] {
                for line in std::fs::read_to_string(dir.join(file)).unwrap_or_default().lines() {
                    if let Some((m, i)) = line.split_once(':') {
                        map.insert(m.to_string(), i.to_string());
                    }
                }
            }
            for line in std::fs::read_to_string(dir.join("globs2")).unwrap_or_default().lines() {
                if line.starts_with('#') {
                    continue;
                }
                let mut f = line.split(':');
                let (Some(w), Some(mime), Some(pattern)) = (f.next(), f.next(), f.next()) else { continue };
                let case_sensitive = f.next().is_some_and(|flags| flags.split(',').any(|x| x == "cs"));
                let idx = db.globs.len();
                db.globs.push(Glob { weight: w.parse().unwrap_or(50), mime: mime.to_string(), pattern: pattern.to_string(), case_sensitive });
                match pattern.strip_prefix("*.") {
                    Some(ext) if !ext.contains(['*', '?', '[']) => db.suffixes.entry(ext.to_lowercase()).or_default().push(idx),
                    _ => db.others.push(idx),
                }
            }
        }
        db
    })
}

/// fnmatch-style match: `*`, `?` and `[...]` classes.
fn glob_match(pattern: &[char], name: &[char]) -> bool {
    match pattern.first() {
        None => name.is_empty(),
        Some('*') => (0..=name.len()).any(|i| glob_match(&pattern[1..], &name[i..])),
        Some('?') => !name.is_empty() && glob_match(&pattern[1..], &name[1..]),
        Some('[') => {
            let Some(end) = pattern.iter().skip(1).position(|&c| c == ']').map(|p| p + 1) else { return false };
            let Some(&c) = name.first() else { return false };
            let class = &pattern[1..end];
            let (negate, class) = match class.first() {
                Some('!') | Some('^') => (true, &class[1..]),
                _ => (false, class),
            };
            let mut hit = false;
            let mut i = 0;
            while i < class.len() {
                if i + 2 < class.len() && class[i + 1] == '-' {
                    hit |= class[i] <= c && c <= class[i + 2];
                    i += 3;
                } else {
                    hit |= class[i] == c;
                    i += 1;
                }
            }
            hit != negate && glob_match(&pattern[end + 1..], &name[1..])
        }
        Some(&p) => name.first() == Some(&p) && glob_match(&pattern[1..], &name[1..]),
    }
}

/// The MIME type of a file name, by its extension or name ("" when nothing matches).
fn mime_for_name(name: &str) -> String {
    let db = mime_db();
    let lower = name.to_lowercase();
    let mut best: Option<(u32, usize, &str)> = None;
    let mut consider = |g: &'static Glob| {
        let rank = (g.weight, g.pattern.len());
        if best.is_none_or(|(w, l, _)| rank > (w, l)) {
            best = Some((rank.0, rank.1, &g.mime));
        }
    };
    for (i, _) in lower.match_indices('.') {
        for &idx in db.suffixes.get(&lower[i + 1..]).into_iter().flatten() {
            let g = &db.globs[idx];
            if !g.case_sensitive || name.ends_with(&g.pattern[1..]) {
                consider(g);
            }
        }
    }
    let lower_chars: Vec<char> = lower.chars().collect();
    let chars: Vec<char> = name.chars().collect();
    for &idx in &db.others {
        let g = &db.globs[idx];
        let pattern: Vec<char> = if g.case_sensitive { g.pattern.chars().collect() } else { g.pattern.to_lowercase().chars().collect() };
        if glob_match(&pattern, if g.case_sensitive { &chars } else { &lower_chars }) {
            consider(g);
        }
    }
    best.map(|(_, _, m)| m.to_string()).unwrap_or_default()
}

/// The user's languages, most preferred first ("de_DE", "de", ...).
pub fn ui_languages() -> Vec<String> {
    let mut out = Vec::new();
    let mut push = |s: &str| {
        let s = s.split(['.', '@']).next().unwrap_or("");
        if s.is_empty() || s == "C" || s == "POSIX" {
            return;
        }
        for l in [s.to_string(), s.split('_').next().unwrap_or(s).to_string()] {
            if !out.contains(&l) {
                out.push(l);
            }
        }
    };
    if let Ok(list) = std::env::var("LANGUAGE") {
        list.split(':').for_each(&mut push);
    }
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(v) = std::env::var(var) {
            if !v.is_empty() {
                push(&v);
                break;
            }
        }
    }
    out
}

/// The human-readable description of a MIME type, in the user's language when the database has it.
fn mime_comment(mime: &str) -> String {
    let langs = ui_languages();
    for dir in &mime_db().dirs {
        let Ok(xml) = std::fs::read_to_string(dir.join(format!("{mime}.xml"))) else { continue };
        let mut plain = None;
        let mut localized: Vec<(String, String)> = Vec::new();
        let mut rest = xml.as_str();
        while let Some(start) = rest.find("<comment") {
            rest = &rest[start + 8..];
            let Some(close) = rest.find('>') else { break };
            let attrs = &rest[..close];
            let Some(end) = rest.find("</comment>") else { break };
            let text = unescape(&rest[close + 1..end]);
            rest = &rest[end..];
            match attrs.split_once("xml:lang=\"").and_then(|(_, a)| a.split('"').next()) {
                Some(lang) => localized.push((lang.to_string(), text)),
                None => plain = plain.or(Some(text)),
            }
        }
        for l in &langs {
            if let Some((_, t)) = localized.iter().find(|(lang, _)| lang == l) {
                return t.clone();
            }
        }
        if let Some(p) = plain {
            return p;
        }
    }
    String::new()
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// Every icon name in the icon themes' mimetypes folders, to tell whether the specific icon of a
/// type exists or the generic one has to stand in.
fn mime_icons() -> &'static std::collections::HashSet<String> {
    static ICONS: OnceLock<std::collections::HashSet<String>> = OnceLock::new();
    ICONS.get_or_init(|| {
        let mut set = std::collections::HashSet::new();
        let mut bases: Vec<PathBuf> = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".icons")).into_iter().collect();
        bases.extend(data_dirs().into_iter().map(|d| d.join("icons")));
        bases.push(PathBuf::from("/usr/share/pixmaps"));
        fn walk(dir: &std::path::Path, depth: u32, in_mimetypes: bool, set: &mut std::collections::HashSet<String>) {
            let Ok(rd) = std::fs::read_dir(dir) else { return };
            for e in rd.flatten() {
                let p = e.path();
                let ft = e.file_type().ok();
                if ft.is_some_and(|t| t.is_dir() || t.is_symlink()) && p.is_dir() {
                    if depth < 4 {
                        walk(&p, depth + 1, in_mimetypes || e.file_name() == "mimetypes", set);
                    }
                } else if in_mimetypes {
                    if let Some(stem) = p.file_stem() {
                        set.insert(stem.to_string_lossy().into_owned());
                    }
                }
            }
        }
        for b in bases {
            walk(&b, 0, false, &mut set);
        }
        set
    })
}

/// "iconName\ncomment" for a file name (extension based), like Dolphin shows the type.
pub fn mime_info(file_name: &str, is_dir: bool) -> String {
    if is_dir {
        return "folder\nFolder".into();
    }
    let mime = mime_for_name(file_name);
    let (icon, comment) = if mime.is_empty() || mime == "application/octet-stream" {
        let comment = match file_name.rfind('.') {
            Some(dot) if dot > 0 => format!("{} File", file_name[dot + 1..].to_uppercase()),
            _ => "File".to_string(),
        };
        ("unknown".to_string(), comment)
    } else {
        let db = mime_db();
        let specific = db.icons.get(&mime).cloned().unwrap_or_else(|| mime.replace('/', "-"));
        let icon = if mime_icons().contains(&specific) {
            specific
        } else {
            db.generic.get(&mime).cloned().unwrap_or_else(|| format!("{}-x-generic", mime.split('/').next().unwrap_or("application")))
        };
        (icon, mime_comment(&mime))
    };
    let mut c = comment.chars();
    let comment = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
    format!("{icon}\n{comment}")
}

// ---------- D-Bus ----------

/// The session bus, connected on first use; None without one.
fn bus() -> Option<&'static Connection> {
    static BUS: OnceLock<Option<Connection>> = OnceLock::new();
    BUS.get_or_init(|| {
        // KWallet's open() waits while the user unlocks the wallet
        zbus::blocking::connection::Builder::session().ok()?.method_timeout(Duration::from_secs(120)).build().ok()
    })
    .as_ref()
}

/// A method call that does not wait for the answer.
fn fire<B>(dest: &str, path: &str, iface: &str, member: &str, body: &B)
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    let Some(conn) = bus() else { return };
    let msg = Message::method_call(path, member)
        .and_then(|m| m.destination(dest))
        .and_then(|m| m.interface(iface))
        .and_then(|m| m.with_flags(Flags::NoReplyExpected))
        .and_then(|m| m.build(body));
    if let Ok(msg) = msg {
        let _ = conn.send(&msg);
    }
}

fn call<B, R>(dest: &str, path: &str, iface: &str, member: &str, body: &B) -> Option<R>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
    R: for<'d> zbus::zvariant::DynamicDeserialize<'d>,
{
    let reply = bus()?.call_method(Some(dest), path, Some(iface), member, body).ok()?;
    reply.body().deserialize::<R>().ok()
}

/// Desktop notification. `url` (may be empty) becomes an x-kde-urls hint, which Plasma shows as a
/// clickable item. False if no notification server answered.
pub fn notify(summary: &str, body: &str, icon: &str, url: &str) -> bool {
    let mut hints: HashMap<&str, Value> = HashMap::new();
    hints.insert("desktop-entry", Value::from("org.koffer.Koffer"));
    if !url.is_empty() {
        hints.insert("x-kde-urls", Value::from(vec![url]));
    }
    let args = ("Koffer", 0u32, icon, summary, body, Vec::<&str>::new(), hints, -1i32);
    call::<_, u32>("org.freedesktop.Notifications", "/org/freedesktop/Notifications", "org.freedesktop.Notifications", "Notify", &args).is_some()
}

const KUISERVER: &str = "org.kde.kuiserver";
const JOBVIEW: &str = "org.kde.JobViewV2";

struct JobViews {
    handler: Option<fn(u64, i32)>,
    ids: HashMap<String, u64>,
    listening: bool,
}

fn job_views() -> &'static Mutex<JobViews> {
    static VIEWS: OnceLock<Mutex<JobViews>> = OnceLock::new();
    VIEWS.get_or_init(|| Mutex::new(JobViews { handler: None, ids: HashMap::new(), listening: false }))
}

/// True when Plasma's job tracker (the notification with a progress bar) is running.
pub fn jobview_available() -> bool {
    call::<_, bool>("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "NameHasOwner", &(KUISERVER,)).unwrap_or(false)
}

/// Shows a job in Plasma's job tracker; returns the view's object path, or "" without a tracker.
/// The notification's Cancel / Pause / Resume buttons call `handler(id, action)` from a D-Bus
/// thread: 0 cancel, 1 pause, 2 resume.
pub fn jobview_start(title: &str, icon: &str, id: u64, handler: fn(u64, i32)) -> String {
    // capabilities: Killable | Suspendable
    let Some(path) = call::<_, OwnedObjectPath>(KUISERVER, "/JobViewServer", "org.kde.JobViewServer", "requestView", &("Koffer", icon, 1i32 | 2)) else {
        return String::new();
    };
    let path = path.to_string();
    fire(KUISERVER, &path, JOBVIEW, "setInfoMessage", &(title,));
    let start_listener = {
        let mut v = job_views().lock().unwrap();
        v.handler = Some(handler);
        v.ids.insert(path.clone(), id);
        !std::mem::replace(&mut v.listening, true)
    };
    if start_listener {
        if let Some(conn) = bus() {
            let rule = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).interface(JOBVIEW).map(|b| b.build());
            if let Ok(rule) = rule {
                if let Ok(iter) = zbus::blocking::MessageIterator::for_match_rule(rule, conn, None) {
                    std::thread::spawn(move || {
                        for msg in iter.flatten() {
                            let header = msg.header();
                            let action = match header.member().map(|m| m.as_str()) {
                                Some("cancelRequested") => 0,
                                Some("suspendRequested") => 1,
                                Some("resumeRequested") => 2,
                                _ => continue,
                            };
                            let Some(path) = header.path().map(|p| p.to_string()) else { continue };
                            let (handler, id) = {
                                let v = job_views().lock().unwrap();
                                (v.handler, v.ids.get(&path).copied())
                            };
                            if let (Some(h), Some(id)) = (handler, id) {
                                h(id, action);
                            }
                        }
                    });
                }
            }
        }
    }
    path
}

/// Percent, current file, and time spent / left (empty when unknown), shown under "Details".
pub fn jobview_update(path: &str, percent: u32, file: &str, time: &str) {
    fire(KUISERVER, path, JOBVIEW, "setPercent", &(percent,));
    if !file.is_empty() {
        fire(KUISERVER, path, JOBVIEW, "setDescriptionField", &(0u32, "File", file));
    }
    if !time.is_empty() {
        fire(KUISERVER, path, JOBVIEW, "setDescriptionField", &(1u32, "Time", time));
    }
}

pub fn jobview_speed(path: &str, bytes_per_second: u64) {
    fire(KUISERVER, path, JOBVIEW, "setSpeed", &(bytes_per_second,));
}

pub fn jobview_suspend(path: &str, suspended: bool) {
    fire(KUISERVER, path, JOBVIEW, "setSuspended", &(suspended,));
}

pub fn jobview_finish(path: &str, error: &str) {
    job_views().lock().unwrap().ids.remove(path);
    fire(KUISERVER, path, JOBVIEW, "terminate", &(error,));
}

// KWallet (kwalletd6), folder "Koffer Archives", key = archive path
const WALLET: &str = "org.kde.kwalletd6";
const WALLET_PATH: &str = "/modules/kwalletd6";
const WALLET_IFACE: &str = "org.kde.KWallet";
const WALLET_FOLDER: &str = "Koffer Archives";
// passwords saved while the app was still called QRAR
const LEGACY_WALLET_FOLDER: &str = "QRAR Archives";
const APP_ID: &str = "Koffer";

pub fn wallet_available() -> bool {
    call::<_, bool>(WALLET, WALLET_PATH, WALLET_IFACE, "isEnabled", &()).unwrap_or(false)
}

/// Opens the local wallet; KWallet may ask the user to unlock it or to allow Koffer.
fn wallet_handle() -> Option<i32> {
    if !wallet_available() {
        return None;
    }
    let name: String = call(WALLET, WALLET_PATH, WALLET_IFACE, "localWallet", &())?;
    call::<_, i32>(WALLET, WALLET_PATH, WALLET_IFACE, "open", &(name, 0i64, APP_ID)).filter(|h| *h >= 0)
}

pub fn wallet_read(key: &str) -> String {
    let Some(h) = wallet_handle() else { return String::new() };
    for folder in [WALLET_FOLDER, LEGACY_WALLET_FOLDER] {
        let value: String = call(WALLET, WALLET_PATH, WALLET_IFACE, "readPassword", &(h, folder, key, APP_ID)).unwrap_or_default();
        if !value.is_empty() {
            return value;
        }
    }
    String::new()
}

pub fn wallet_write(key: &str, value: &str) -> bool {
    let Some(h) = wallet_handle() else { return false };
    let _ = call::<_, bool>(WALLET, WALLET_PATH, WALLET_IFACE, "createFolder", &(h, WALLET_FOLDER, APP_ID));
    call::<_, i32>(WALLET, WALLET_PATH, WALLET_IFACE, "writePassword", &(h, WALLET_FOLDER, key, value, APP_ID)) == Some(0)
}

// Drag-out from archives, the way Ark does it: the drag carries only our bus name and the path of an
// object implementing org.kde.ark.DndExtract. When the drop lands, Dolphin / the desktop
// (KIO::DropJob) calls extractSelectedFilesTo(dir) and the handler gets the folder.
const DND_PATH: &str = "/DndExtract";
const DND_IFACE: &str = "org.kde.ark.DndExtract";

struct DndExtract {
    handler: fn(&str),
}

#[zbus::interface(name = "org.kde.ark.DndExtract")]
impl DndExtract {
    // the reply goes out when this returns; the handler only queues the extraction job
    #[zbus(name = "extractSelectedFilesTo")]
    fn extract_selected_files_to(&self, path: String) {
        (self.handler)(&path);
    }
}

/// Registers the drop-extract object once; returns our unique bus name, or "" without a session bus.
pub fn dnd_register(handler: fn(&str)) -> String {
    static REGISTERED: OnceLock<bool> = OnceLock::new();
    let Some(conn) = bus() else { return String::new() };
    if !*REGISTERED.get_or_init(|| conn.object_server().at(DND_PATH, DndExtract { handler }).is_ok()) {
        return String::new();
    }
    conn.unique_name().map(|n| n.to_string()).unwrap_or_default()
}

/// Self-test helper: calls extractSelectedFilesTo(dir) on our own object over the session bus,
/// exactly as KIO would. Asynchronous; false if the call could not be sent.
pub fn dnd_call_self(dir: &str) -> bool {
    let Some(name) = bus().and_then(|c| c.unique_name()).map(|n| n.to_string()) else { return false };
    fire(&name, DND_PATH, DND_IFACE, "extractSelectedFilesTo", &(dir,));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(grouped(1234567, ","), "1,234,567");
        assert_eq!(grouped(999, ","), "999");
        let s = format_size(14_925_000_000);
        assert!(s.starts_with("13") && s.ends_with(" GiB"), "{s}");
        assert!(format_size(512).ends_with(" bytes"));
    }

    #[test]
    fn globs() {
        let p: Vec<char> = "*.[1-9]".chars().collect();
        assert!(glob_match(&p, &"ls.1".chars().collect::<Vec<_>>()));
        assert!(!glob_match(&p, &"ls.x".chars().collect::<Vec<_>>()));
        assert!(glob_match(&"Makefile".chars().collect::<Vec<_>>(), &"Makefile".chars().collect::<Vec<_>>()));
    }

    #[test]
    fn mime_lookup() {
        if mime_db().globs.is_empty() {
            return; // no shared-mime-info on this machine
        }
        assert_eq!(mime_for_name("a.tar.gz"), "application/x-compressed-tar");
        assert_eq!(mime_for_name("photo.JPG"), "image/jpeg");
        assert!(mime_info("x.qqqzz", false).starts_with("unknown\nQQQZZ File"));
        assert!(mime_info("notes.txt", false).contains('\n'));
    }
}
