//! The QML-facing backend object. Holds navigation state (folder or archive stack), builds the
//! file list, runs archive jobs on worker threads and relays progress/questions to QML.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
        include!("cxx-qt-lib/qhash.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;
        include!(<QtCore/QAbstractListModel>);
        type QAbstractListModel;
    }

    // Qt and KDE calls with no wrapper in cxx-qt-lib, bound straight to their headers
    unsafe extern "C++" {
        include!("cxx-qt-lib/qimage.h");
        type QImage = cxx_qt_lib::QImage;
        include!("cxx-qt-lib/qregion.h");
        type QRegion = cxx_qt_lib::QRegion;
        // the same C++ classes as cxx-qt-lib's, under names of our own so methods can be added
        #[cxx_name = "QImage"]
        type ImageRef;
        #[cxx_name = "QGuiApplication"]
        type GuiApplication;
        #[cxx_name = "QCoreApplication"]
        type CoreApplication;
        include!(<QtGui/QWindow>);
        type QWindow;
        include!(<QtQuick/QQuickWindow>);
        type QQuickWindow;
        include!(<QtCore/QTranslator>);
        type QTranslator;
        include!(<KWindowEffects>);

        /// Lets windows go translucent (the frosted setting); call before any window exists.
        #[Self = "QQuickWindow"]
        #[rust_name = "set_default_alpha_buffer"]
        fn setDefaultAlphaBuffer(use_alpha: bool);
        /// Renders the window's scene into an image; works offscreen too.
        #[rust_name = "grab_window"]
        fn grabWindow(self: Pin<&mut QQuickWindow>) -> QImage;
        #[rust_name = "save_image"]
        unsafe fn save(self: &ImageRef, file_name: &QString, format: *const c_char, quality: i32) -> bool;
        #[Self = "GuiApplication"]
        #[rust_name = "set_desktop_file_name"]
        fn setDesktopFileName(name: &QString);
        /// Whether the app quits when its last window closes (headless runs end themselves).
        #[Self = "GuiApplication"]
        #[rust_name = "set_quit_on_last_window_closed"]
        fn setQuitOnLastWindowClosed(quit: bool);
        #[Self = "CoreApplication"]
        #[rust_name = "install_translator"]
        unsafe fn installTranslator(translator: *mut QTranslator) -> bool;
        /// Asks the compositor (KWin) to blur what is behind the window.
        #[namespace = "KWindowEffects"]
        #[rust_name = "enable_blur_behind"]
        unsafe fn enableBlurBehind(window: *mut QWindow, enable: bool, region: &QRegion);
    }

    // Loads Koffer's translations (koffer_<language>.qm) when the QML engine creates it, before
    // the main window, and installs itself for qsTr().
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[base = QTranslator]
        type Translator = super::TranslatorRust;

        #[inherit]
        fn load(self: Pin<&mut Translator>, file_name: &QString, directory: &QString, search_delimiters: &QString, suffix: &QString) -> bool;
    }

    impl cxx_qt::Initialize for Translator {}

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[base = QAbstractListModel]
        #[qproperty(QString, location)]
        #[qproperty(QString, title)]
        #[qproperty(bool, in_archive)]
        #[qproperty(bool, writable)]
        #[qproperty(i32, count)]
        #[qproperty(QString, total_text)]
        #[qproperty(QString, comment)]
        #[qproperty(bool, busy)]
        #[qproperty(i32, progress)]
        #[qproperty(QString, job_title)]
        #[qproperty(QString, job_heading)]
        #[qproperty(QString, job_file)]
        #[qproperty(QString, job_speed)]
        #[qproperty(i32, job_eta)]
        #[qproperty(bool, paused)]
        #[qproperty(bool, has_password)]
        #[qproperty(i32, sort_column)]
        #[qproperty(bool, sort_ascending)]
        #[qproperty(bool, show_hidden)]
        #[qproperty(bool, flat_view)]
        #[qproperty(bool, translucent)]
        #[qproperty(QString, jobs)]
        #[qproperty(QString, tabs)]
        #[qproperty(QString, filter)]
        #[qproperty(bool, can_go_back)]
        #[qproperty(bool, can_go_forward)]
        type Backend = super::BackendRust;

        #[qsignal]
        fn job_finished(self: Pin<&mut Backend>, kind: QString, ok: bool, message: QString, data: QString);
        #[qsignal]
        fn password_needed(self: Pin<&mut Backend>, archive: QString, wrong: bool);
        #[qsignal]
        fn conflict(self: Pin<&mut Backend>, info: QString);
        #[qsignal]
        fn select_names(self: Pin<&mut Backend>, names: QString);
        #[qsignal]
        fn temp_modified(self: Pin<&mut Backend>, info: QString);
        #[qsignal]
        fn error(self: Pin<&mut Backend>, message: QString);
        #[qsignal]
        fn preview_ready(self: Pin<&mut Backend>, info: QString);
        /// thumbnails that are ready: {"row name": "file:///...png", ...}
        #[qsignal]
        fn thumbnails_ready(self: Pin<&mut Backend>, info: QString);
        #[qsignal]
        fn extract_plan_ready(self: Pin<&mut Backend>, info: QString);
        #[qsignal]
        fn confirm_needed(self: Pin<&mut Backend>, info: QString);

        #[qinvokable]
        fn startup(self: Pin<&mut Backend>) -> QString;
        #[qinvokable]
        fn navigate(self: Pin<&mut Backend>, path: &QString);
        #[qinvokable]
        fn activate(self: Pin<&mut Backend>, name: &QString) -> QString;
        #[qinvokable]
        fn open_inside(self: Pin<&mut Backend>, name: &QString);
        #[qinvokable]
        fn can_open_inside(self: &Backend, name: &QString) -> bool;
        #[qinvokable]
        fn go_up(self: Pin<&mut Backend>);
        /// Back / Forward through the folders and archives this tab showed.
        #[qinvokable]
        fn go_back(self: Pin<&mut Backend>);
        #[qinvokable]
        fn go_forward(self: Pin<&mut Backend>);
        #[qinvokable]
        fn refresh(self: Pin<&mut Backend>);
        #[qinvokable]
        fn set_sort(self: Pin<&mut Backend>, column: i32);
        #[qinvokable]
        fn toggle_hidden(self: Pin<&mut Backend>);
        #[qinvokable]
        fn toggle_flat(self: Pin<&mut Backend>);
        #[qinvokable]
        fn selection_text(self: &Backend, names: &QString) -> QString;
        #[qinvokable]
        fn path_choices(self: &Backend) -> QString;
        #[qinvokable]
        fn formats(self: &Backend) -> QString;
        #[qinvokable]
        fn auto_plan(self: &Backend, req: &QString) -> QString;
        #[qinvokable]
        fn add_defaults(self: &Backend, names: &QString, external: &QString) -> QString;
        #[qinvokable]
        fn start_add(self: Pin<&mut Backend>, spec: &QString);
        #[qinvokable]
        fn extract_defaults(self: &Backend, names: &QString) -> QString;
        #[qinvokable]
        fn start_extract(self: Pin<&mut Backend>, names: &QString, opts: &QString);
        #[qinvokable]
        fn start_test(self: Pin<&mut Backend>, names: &QString);
        #[qinvokable]
        fn start_delete(self: Pin<&mut Backend>, names: &QString);
        #[qinvokable]
        fn start_rename(self: Pin<&mut Backend>, old_name: &QString, new_name: &QString);
        #[qinvokable]
        fn start_move(self: Pin<&mut Backend>, names: &QString, target: &QString);
        #[qinvokable]
        fn start_view(self: Pin<&mut Backend>, name: &QString);
        #[qinvokable]
        fn start_open_external(self: Pin<&mut Backend>, name: &QString);
        #[qinvokable]
        fn start_repair(self: Pin<&mut Backend>, names: &QString);
        #[qinvokable]
        fn start_info(self: Pin<&mut Backend>, names: &QString);
        #[qinvokable]
        fn start_find(self: Pin<&mut Backend>, params: &QString);
        #[qinvokable]
        fn reveal(self: Pin<&mut Backend>, result: &QString);
        #[qinvokable]
        fn drag_data(self: Pin<&mut Backend>, names: &QString) -> QString;
        #[qinvokable]
        fn toggle_expand(self: Pin<&mut Backend>, name: &QString);
        #[qinvokable]
        fn collapse_all(self: Pin<&mut Backend>);
        #[qinvokable]
        fn dnd_self_test(self: Pin<&mut Backend>, dir: &QString) -> bool;
        #[qinvokable]
        fn read_view(self: &Backend, path: &QString, mode: &QString) -> QString;
        #[qinvokable]
        fn request_preview(self: Pin<&mut Backend>, name: &QString);
        #[qinvokable]
        fn request_thumbnails(self: Pin<&mut Backend>, names: &QString);
        #[qinvokable]
        fn plan_extract(self: Pin<&mut Backend>, names: &QString, opts: &QString);
        #[qinvokable]
        fn start_checksums(self: Pin<&mut Backend>, names: &QString);
        #[qinvokable]
        fn start_verify(self: Pin<&mut Backend>, manifest: &QString);
        #[qinvokable]
        fn start_compare(self: Pin<&mut Backend>, names: &QString, other: &QString);
        #[qinvokable]
        fn start_convert(self: Pin<&mut Backend>, names: &QString, spec: &QString);
        #[qinvokable]
        fn start_protect(self: Pin<&mut Backend>, names: &QString, redundancy: i32);
        #[qinvokable]
        fn comment_supported(self: &Backend) -> bool;
        #[qinvokable]
        fn start_join(self: Pin<&mut Backend>, names: &QString);
        #[qinvokable]
        fn start_set_comment(self: Pin<&mut Backend>, text: &QString);
        #[qinvokable]
        fn save_manifest(self: Pin<&mut Backend>, rows: &QString, path: &QString, algo: &QString) -> bool;
        #[qinvokable]
        fn answer_password(self: Pin<&mut Backend>, password: &QString, ok: bool, remember: bool, archive: &QString);
        #[qinvokable]
        fn wallet_ok(self: &Backend) -> bool;
        #[qinvokable]
        fn answer_confirm(self: Pin<&mut Backend>, yes: bool);
        #[qinvokable]
        fn answer_conflict(self: Pin<&mut Backend>, choice: &QString, new_name: &QString);
        #[qinvokable]
        fn cancel_job(self: Pin<&mut Backend>);
        #[qinvokable]
        fn cancel_job_id(self: Pin<&mut Backend>, id: i32);
        #[qinvokable]
        fn new_tab(self: Pin<&mut Backend>);
        #[qinvokable]
        fn close_tab(self: Pin<&mut Backend>, index: i32);
        #[qinvokable]
        fn switch_tab(self: Pin<&mut Backend>, index: i32);
        #[qinvokable]
        fn set_job_paused(self: Pin<&mut Backend>, paused: bool);
        #[qinvokable]
        fn set_background(self: Pin<&mut Backend>, background: bool);
        #[qinvokable]
        fn tray_covers_focus(self: &Backend) -> bool;
        #[qinvokable]
        unsafe fn save_window_image(self: &Backend, window: *mut QQuickWindow, path: &QString) -> bool;
        #[qinvokable]
        fn tray_refresh(self: Pin<&mut Backend>);
        #[qinvokable]
        fn set_default_password(self: Pin<&mut Backend>, password: &QString);
        #[qinvokable]
        fn list_dirs(self: &Backend, path: &QString) -> QString;
        #[qinvokable]
        fn make_dir(self: Pin<&mut Backend>, parent: &QString, name: &QString) -> QString;
        #[qinvokable]
        fn settings(self: &Backend) -> QString;
        #[qinvokable]
        fn save_settings(self: Pin<&mut Backend>, json: &QString);
        #[qinvokable]
        unsafe fn apply_window_effects(self: &Backend, window: *mut QQuickWindow);
        #[qinvokable]
        fn update_temp(self: Pin<&mut Backend>, info: &QString);
        #[qinvokable]
        fn match_mask(self: &Backend, mask: &QString) -> QString;
        #[qinvokable]
        fn trash_paths(self: Pin<&mut Backend>, paths: &QString);
        #[qinvokable]
        fn url_paths(self: &Backend, urls: &QString) -> QString;
        /// The archive shown now, for the Wizard: {"path", "name"}, or {} when browsing folders.
        #[qinvokable]
        fn current_archive(self: &Backend) -> QString;
        /// Where the Wizard unpacks an archive by default: ~/Extracted/<archive name without extension>.
        #[qinvokable]
        fn wizard_extract_dest(self: &Backend, archive: &QString) -> QString;
        /// "dir", "file" or "" (missing) for a typed path ("~" and file:// URLs allowed).
        #[qinvokable]
        fn path_kind(self: &Backend, path: &QString) -> QString;
        #[qinvokable]
        fn home_dir(self: &Backend) -> QString;
        #[qinvokable]
        fn job_speed_history(self: &Backend) -> QString;
        #[qinvokable]
        fn full_paths(self: &Backend, names: &QString) -> QString;
        #[qinvokable]
        fn copy_files(self: Pin<&mut Backend>, names: &QString) -> QString;
        #[qinvokable]
        fn is_archive_name(self: &Backend, name: &QString) -> bool;
        #[qinvokable]
        fn log_path(self: &Backend) -> QString;
        #[qinvokable]
        fn apply_filter(self: Pin<&mut Backend>, text: &QString);
        #[qinvokable]
        fn recent_archives(self: &Backend) -> QString;
        #[qinvokable]
        fn clear_recent(self: Pin<&mut Backend>);
        #[qinvokable]
        fn save_session(self: Pin<&mut Backend>);
        #[qinvokable]
        fn undo_info(self: &Backend) -> QString;
        #[qinvokable]
        fn user_guide(self: &Backend) -> QString;
        #[qinvokable]
        fn version(self: &Backend) -> QString;
        #[qinvokable]
        fn start_undo(self: Pin<&mut Backend>);
        #[qinvokable]
        fn send_notification(self: &Backend, summary: &QString, body: &QString, icon: &QString, path: &QString) -> bool;
    }

    // QAbstractListModel plumbing: the file list is exposed to QML as a real model.
    unsafe extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginResetModel"]
        fn begin_reset_model(self: Pin<&mut Backend>);
        #[inherit]
        #[cxx_name = "endResetModel"]
        fn end_reset_model(self: Pin<&mut Backend>);
    }

    unsafe extern "RustQt" {
        #[qinvokable]
        #[cxx_override]
        fn data(self: &Backend, index: &QModelIndex, role: i32) -> QVariant;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &Backend, parent: &QModelIndex) -> i32;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &Backend) -> QHash_i32_QByteArray;
        #[qinvokable]
        #[cxx_name = "rowName"]
        fn row_name(self: &Backend, row: i32) -> QString;
        #[qinvokable]
        #[cxx_name = "rowIsUp"]
        fn row_is_up(self: &Backend, row: i32) -> bool;
        #[qinvokable]
        #[cxx_name = "rowIsDir"]
        fn row_is_dir(self: &Backend, row: i32) -> bool;
        #[qinvokable]
        #[cxx_name = "rowNames"]
        fn row_names(self: &Backend) -> QString;
        #[qinvokable]
        #[cxx_name = "rowIndex"]
        fn row_index(self: &Backend, name: &QString) -> i32;
    }

    impl cxx_qt::Threading for Backend {}
}

use crate::core::entry::{self, Index};
use crate::core::compare::{self, Side};
use crate::core::hashing;
use crate::core::search;
use crate::core::job::{Choice, Conflict, Ctx, Meter, OpError, Rate};
use crate::core::ops::{self, AddSpec, ExtractOpts, Opened};
use crate::core::util;
use crate::host;
use crate::thumbs;
use core::pin::Pin;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QByteArray, QHash, QHashPair_i32_QByteArray, QModelIndex, QString, QVariant};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};

fn q(s: impl AsRef<str>) -> QString {
    QString::from(s.as_ref())
}

/// Command line request saved by main() for QML to pick up.
pub static STARTUP: OnceLock<Value> = OnceLock::new();

enum Answer {
    Password(Option<String>),
    Conflict(Choice, Option<String>),
    Confirm(bool),
}

#[derive(Clone, Default)]
struct Row {
    n: String,
    d: bool,
    up: bool,
    s: String,
    p: String,
    t: String,
    m: String,
    c: String,
    x: String,
    a: String,
    i: String,
    e: bool,
    size: u64,
    packed: u64,
    mtime: i64,
    path: String,
    /// Details view tree: nesting level, folder has entries, folder is expanded
    depth: u32,
    kids: bool,
    open: bool,
    /// an entry of an archive opened in the folder tree (not a file on disk)
    inner: bool,
}

#[derive(Clone)]
struct Level {
    arc: Opened,
    dir: String,
    display: String,
}

struct TempWatch {
    file: PathBuf,
    archive: PathBuf,
    prefix: String,
    password: Option<String>,
}

/// A parked tab. The active tab's state lives in `State::fs_dir` / `State::stack`; its entry
/// here is an empty placeholder until another tab is activated.
#[derive(Default)]
struct Tab {
    id: u64,
    fs_dir: PathBuf,
    stack: Vec<Level>,
    /// Back / Forward history (mouse side buttons, Alt+Left / Alt+Right): locations as `navigate`
    /// takes them, and the one shown now
    back: Vec<String>,
    forward: Vec<String>,
    shown: String,
    /// a Back / Forward step on its way (archives open in the background): (place, going back)
    stepping: Option<(String, bool)>,
}

/// A running job.
struct JobSlot {
    id: u64,
    tab: u64,
    kind: String,
    title: String,
    heading: String,
    heavy: bool,
    tx: Sender<Answer>,
    cancel: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    background: Arc<AtomicBool>,
    meter: Arc<Meter>,
    started: std::time::Instant,
    view: Option<String>,
    tray_off: bool,
    remember: Option<(String, String)>,
    progress: u32,
    file: String,
    paused: bool,
}

type Work = Box<dyn FnOnce(&Ctx) -> Outcome + Send>;

/// A job waiting for its lane.
struct Pending {
    id: u64,
    tab: u64,
    kind: String,
    title: String,
    heading: String,
    work: Work,
}

/// Jobs that read or write whole archives run one at a time (and never write the same archive
/// concurrently); everything else is "light" and may run next to them.
const HEAVY: [&str; 14] = ["extract", "add", "test", "delete", "rename", "convert", "protect", "repair", "join", "comment", "checksums", "compare", "verify", "undo"];

impl State {
    fn ensure_tab(&mut self) {
        if self.tabs.is_empty() {
            self.next_tab = 1;
            self.tabs.push(Tab { id: 1, ..Default::default() });
            self.active = 0;
        }
    }
    fn tab_id(&self) -> u64 {
        self.tabs.get(self.active).map(|t| t.id).unwrap_or(1)
    }
    /// Parks the active tab's navigation state in `tabs`.
    fn store_active(&mut self) {
        self.ensure_tab();
        let a = self.active;
        self.tabs[a].fs_dir = self.fs_dir.clone();
        self.tabs[a].stack = std::mem::take(&mut self.stack);
    }
    /// Makes tab `i` the active one (call `store_active` first).
    fn load_active(&mut self, i: usize) {
        self.active = i;
        self.fs_dir = self.tabs[i].fs_dir.clone();
        self.stack = std::mem::take(&mut self.tabs[i].stack);
    }
}

/// Where a tab is, as a path `navigate` can reopen (nested archives reopen their outer archive).
fn tab_location(fs_dir: &Path, stack: &[Level]) -> String {
    match stack.first() {
        Some(lv) if stack.len() == 1 && !lv.dir.is_empty() => format!("{}/{}", lv.display, lv.dir),
        Some(lv) => lv.display.clone(),
        None => fs_dir.to_string_lossy().to_string(),
    }
}

/// A folder, a file, or a path inside an existing archive file (/x/a.zip/sub).
fn location_exists(p: &str) -> bool {
    let mut probe = PathBuf::from(p);
    loop {
        if probe.exists() {
            return probe.is_dir() || probe.is_file();
        }
        if !probe.pop() {
            return false;
        }
    }
}

fn tab_title(fs_dir: &Path, stack: &[Level]) -> String {
    match stack.last() {
        Some(lv) => {
            let base = util::file_name_of(Path::new(&lv.display));
            if lv.dir.is_empty() {
                base
            } else {
                format!("{base}/{}", entry::base(&lv.dir))
            }
        }
        None => {
            let n = util::file_name_of(fs_dir);
            if n.is_empty() {
                "/".into()
            } else {
                n
            }
        }
    }
}

#[derive(Default)]
pub struct State {
    fs_dir: PathBuf,
    stack: Vec<Level>,
    view: Vec<Row>,
    /// name -> row in `view` (built by rebuild), so lookups by name are O(1)
    view_index: std::collections::HashMap<String, usize>,
    jobs: Vec<JobSlot>,
    queue: std::collections::VecDeque<Pending>,
    next_job: u64,
    /// job currently showing a question (password / replace / confirm)
    asking: Option<u64>,
    /// held by a worker while it waits for an answer, so questions come one at a time
    question_lock: Arc<Mutex<()>>,
    tabs: Vec<Tab>,
    active: usize,
    /// location the quick filter was typed in; showing any other location clears it
    filter_loc: String,
    /// folders expanded in the Details view tree (names relative to `expand_loc`)
    expanded: std::collections::HashSet<String>,
    expand_loc: String,
    /// archives opened in the folder tree, by their path on disk
    tree_arcs: std::collections::HashMap<PathBuf, Opened>,
    next_tab: u64,
    /// set while a job result is applied to a tab that is not shown: no redraws
    suppress: bool,
    temps: Vec<TempWatch>,
    settings: Value,
    preview_gen: Arc<AtomicU64>,
    /// set when a newer preview is asked for, so the older one stops reading
    preview_cancel: Arc<AtomicBool>,
    thumb_gen: Arc<AtomicU64>,
    /// bumped for every extraction preview asked for; older answers are dropped
    plan_gen: Arc<AtomicU64>,
}

/// See the `Translator` QML type in the bridge.
#[derive(Default)]
pub struct TranslatorRust;

impl cxx_qt::Initialize for qobject::Translator {
    fn initialize(mut self: Pin<&mut Self>) {
        let mut dirs: Vec<String> = std::env::var("KOFFER_TRANSLATIONS").ok().filter(|d| !d.is_empty()).into_iter().collect();
        let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".local/share"));
        dirs.push(data.join("koffer/translations").to_string_lossy().into_owned());
        if let Some(bin) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
            dirs.push(bin.join("../share/koffer/translations").to_string_lossy().into_owned());
        }
        dirs.push("/usr/share/koffer/translations".into());
        for lang in host::ui_languages() {
            // the texts are written in English
            if lang == "en" || lang.starts_with("en_") {
                return;
            }
            for dir in &dirs {
                if self.as_mut().load(&q(format!("koffer_{lang}")), &q(dir), &q("_"), &q(".qm")) {
                    use cxx_qt::casting::Upcast;
                    // SAFETY: the QML engine keeps this object until the application quits
                    unsafe {
                        let base = <qobject::Translator as Upcast<qobject::QTranslator>>::upcast_ptr(&*self);
                        qobject::CoreApplication::install_translator(base.cast_mut());
                    }
                    return;
                }
            }
        }
    }
}

pub struct BackendRust {
    location: QString,
    title: QString,
    in_archive: bool,
    writable: bool,
    count: i32,
    total_text: QString,
    comment: QString,
    busy: bool,
    progress: i32,
    job_title: QString,
    job_heading: QString,
    job_file: QString,
    job_speed: QString,
    job_eta: i32,
    paused: bool,
    has_password: bool,
    sort_column: i32,
    sort_ascending: bool,
    show_hidden: bool,
    flat_view: bool,
    translucent: bool,
    jobs: QString,
    tabs: QString,
    filter: QString,
    can_go_back: bool,
    can_go_forward: bool,
    st: State,
}

impl Default for BackendRust {
    fn default() -> Self {
        let settings = load_settings();
        ops::set_backup(settings["backupArchives"].as_bool().unwrap_or(false));
        let show_hidden = settings["showHidden"].as_bool().unwrap_or(false);
        let flat_view = settings["flatView"].as_bool().unwrap_or(false);
        let translucent = settings["translucent"].as_bool().unwrap_or(false);
        BackendRust {
            location: QString::default(),
            title: q("Koffer"),
            in_archive: false,
            writable: false,
            count: 0,
            total_text: QString::default(),
            comment: QString::default(),
            busy: false,
            progress: 0,
            job_title: QString::default(),
            job_heading: QString::default(),
            job_file: QString::default(),
            job_speed: QString::default(),
            job_eta: -1,
            paused: false,
            has_password: false,
            sort_column: 0,
            sort_ascending: true,
            show_hidden,
            flat_view,
            translucent,
            jobs: q("[]"),
            tabs: q("[]"),
            filter: QString::default(),
            can_go_back: false,
            can_go_forward: false,
            st: State { settings, ..Default::default() },
        }
    }
}

// ---------- settings ----------

fn settings_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"));
    base.join("koffer").join("settings.json")
}

fn load_settings() -> Value {
    let mut v: Value = std::fs::read_to_string(settings_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!({}));
    let defaults = json!({
        "defaultFormat": "7z", "defaultLevel": 3, "extractToSubfolder": true, "openAfterExtract": false,
        "showHidden": false, "flatView": false, "favorites": [], "destHistory": [], "confirmDelete": true,
        "deleteArchive": 0, "keepBroken": false, "overwrite": 0, "update": 0, "lastDir": "", "notifications": true, "trayProgress": true, "kwallet": false, "safetyChecks": true, "backupArchives": false, "recentArchives": [], "restoreSession": false, "session": [], "sessionActive": 0, "translucent": false, "classicMenu": false
    });
    if !v.is_object() {
        v = json!({});
    }
    for (k, d) in defaults.as_object().unwrap() {
        if v.get(k).is_none() {
            v[k] = d.clone();
        }
    }
    v
}

fn store_settings(v: &Value) {
    let p = settings_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(p, serde_json::to_string_pretty(v).unwrap_or_default());
}

// ---------- helpers ----------

fn names_of(json_list: &QString) -> Vec<String> {
    let names: Vec<String> = serde_json::from_str::<Vec<String>>(&json_list.to_string()).unwrap_or_default().into_iter().filter(|n| n != "..").collect();
    outermost(names)
}

/// Drops names inside another selected name ("docs/a.txt" when "docs" is selected too): a selected
/// folder already brings everything in it, and listing its contents again would extract, hash,
/// count or delete them twice. Keeps the order of the rest.
fn outermost(names: Vec<String>) -> Vec<String> {
    let set: std::collections::HashSet<&str> = names.iter().map(String::as_str).collect();
    let inside = |n: &str| n.char_indices().any(|(i, c)| c == '/' && i > 0 && set.contains(&n[..i]));
    let keep: Vec<bool> = names.iter().map(|n| !inside(n)).collect();
    let mut seen = std::collections::HashSet::new();
    names.into_iter().zip(keep).filter(|(n, k)| *k && seen.insert(n.clone())).map(|(n, _)| n).collect()
}

fn expand(path: &str) -> PathBuf {
    let p = path.trim();
    let p = p.strip_prefix("file://").map(percent_decode).unwrap_or_else(|| p.to_string());
    if p == "~" || p.starts_with("~/") {
        let home = std::env::var("HOME").unwrap_or_default();
        return PathBuf::from(format!("{home}{}", &p[1..]));
    }
    PathBuf::from(p)
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz");
            if let Ok(v) = u8::from_str_radix(hex, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn file_url(p: &Path) -> String {
    let mut s = String::from("file://");
    for b in p.to_string_lossy().bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

/// KOFFER_TRACE=1 prints timing of expensive steps to stderr.
fn trace_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("KOFFER_TRACE").is_some())
}
/// Jobs that get a Plasma job notification.
const TRACKED: [&str; 9] = ["extract", "add", "test", "delete", "rename", "repair", "convert", "protect", "checksums"];

/// For the job notifications' buttons, which arrive outside any Backend call.
static TRAY_THREAD: Mutex<Option<cxx_qt::CxxQtThread<qobject::Backend>>> = Mutex::new(None);

fn tray_button(id: u64, action: i32) {
    let Some(thread) = TRAY_THREAD.lock().unwrap().clone() else { return };
    let _ = thread.queue(move |b: Pin<&mut qobject::Backend>| b.tray_action(id, action));
}

/// 125 -> "2:05", 3725 -> "1:02:05"
/// "52.3 MB/s"
fn speed_text(r: Rate) -> String {
    format!("{}/s", util::human(r.bytes_per_sec as u64))
}

impl JobSlot {
    /// Current speed, none while paused.
    fn rate(&self) -> Option<Rate> {
        if self.paused {
            None
        } else {
            self.meter.smooth_rate()
        }
    }
}

fn clock(secs: u64) -> String {
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{}:{:02}", secs / 60, secs % 60)
    }
}

/// The drag that is in flight from inside an archive, waiting for the drop target to call back.
struct DndPending {
    thread: cxx_qt::CxxQtThread<qobject::Backend>,
    arc: Opened,
    sel: Vec<String>,
    base: String,
}
static DND: Mutex<Option<DndPending>> = Mutex::new(None);

/// Called by the D-Bus object (on the GUI thread) when a drop target asks for the files.
fn dnd_dropped(dir: &str) {
    let Some(p) = DND.lock().unwrap().take() else { return };
    let dir = dir.to_string();
    let thread = p.thread.clone();
    let _ = thread.queue(move |b: Pin<&mut qobject::Backend>| b.dnd_extract(dir, p));
}

static MIME_NANOS: AtomicU64 = AtomicU64::new(0);

/// Type text and icon name, cached per lower-case extension (or per whole name when there is
/// none): the MIME database and icon-theme lookups cost ~8 µs each, which adds up to seconds on
/// archives with hundreds of thousands of files.
fn type_and_icon(name: &str, is_dir: bool) -> (String, String) {
    static CACHE: OnceLock<Mutex<std::collections::HashMap<String, (String, String)>>> = OnceLock::new();
    let key = if is_dir {
        "/".to_string()
    } else {
        match name.rfind('.') {
            Some(i) if i > 0 => name[i..].to_lowercase(),
            _ => format!("={}", name.to_lowercase()),
        }
    };
    let cache = CACHE.get_or_init(|| Mutex::new(std::collections::HashMap::new()));
    if let Some(hit) = cache.lock().ok().and_then(|c| c.get(&key).cloned()) {
        return hit;
    }
    let started = std::time::Instant::now();
    let info = host::mime_info(name, is_dir);
    MIME_NANOS.fetch_add(started.elapsed().as_nanos() as u64, Ordering::Relaxed);
    let mut parts = info.splitn(2, '\n');
    let icon = parts.next().unwrap_or("unknown").to_string();
    let kind = parts.next().unwrap_or("").to_string();
    if let Ok(mut c) = cache.lock() {
        c.insert(key, (kind.clone(), icon.clone()));
    }
    (kind, icon)
}

/// One archive entry as a list row, shown under `name` (relative to the current folder).
fn arc_row(idx: &Index, e: &entry::Entry, name: String) -> Row {
    let (size, packed) = if e.is_dir { idx.dir_totals(&e.path) } else { (e.size, e.packed.unwrap_or(0)) };
    let (t, i) = type_and_icon(entry::base(&e.path), e.is_dir);
    Row {
        n: name,
        d: e.is_dir,
        up: false,
        s: util::group(size),
        p: if e.packed.is_some() || e.is_dir { util::group(packed) } else { String::new() },
        t,
        m: util::fmt_time(e.mtime),
        c: if e.is_dir { String::new() } else { e.crc.clone() },
        x: e.method.clone(),
        a: e.attrs.clone(),
        i,
        e: e.encrypted,
        size,
        packed,
        mtime: e.mtime.unwrap_or(0),
        path: e.path.clone(),
        kids: e.is_dir && !idx.children(&e.path).is_empty(),
        ..Default::default()
    }
}

/// The entries of a folder on disk as list rows; `prefix` (relative path of `dir`, may be empty)
/// goes in front of each name. Folders show how many items they hold, like Dolphin.
fn fs_rows(dir: &Path, prefix: &str, show_hidden: bool) -> Vec<Row> {
    let mut rows = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return rows };
    for de in rd.flatten() {
        let name = de.file_name().to_string_lossy().to_string();
        if !show_hidden && name.starts_with('.') {
            continue;
        }
        let path = de.path();
        let md = match std::fs::metadata(&path).or_else(|_| std::fs::symlink_metadata(&path)) {
            Ok(m) => m,
            Err(_) => continue,
        };
        let is_dir = md.is_dir();
        let (t, mut i) = type_and_icon(&name, is_dir);
        let mut items = 0usize;
        if is_dir {
            if let Some(special) = special_folder_icon(&path) {
                i = special.to_string();
            }
            items = std::fs::read_dir(&path).map(|rd| rd.flatten().filter(|d| show_hidden || !d.file_name().to_string_lossy().starts_with('.')).count()).unwrap_or(0);
        }
        rows.push(Row {
            n: if prefix.is_empty() { name } else { format!("{prefix}/{name}") },
            d: is_dir,
            up: false,
            s: if is_dir { plural(items, "item", "items") } else { util::group(md.len()) },
            p: String::new(),
            t,
            m: util::fmt_time(util::mtime_of(&md)),
            i,
            size: if is_dir { 0 } else { md.len() },
            mtime: util::mtime_of(&md).unwrap_or(0),
            path: path.to_string_lossy().to_string(),
            // archives open in place too
            kids: items > 0 || (!is_dir && (util::openable_inside(&path.to_string_lossy()) || util::is_archive_file(&path))),
            ..Default::default()
        });
    }
    rows
}

/// Dolphin's icons for the home folder and the XDG user folders (Desktop, Documents, ...).
fn special_folder_icon(path: &Path) -> Option<&'static str> {
    static DIRS: OnceLock<Vec<(PathBuf, &'static str)>> = OnceLock::new();
    let dirs = DIRS.get_or_init(|| {
        let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
        let defaults = [
            ("DESKTOP", "Desktop", "user-desktop"),
            ("DOCUMENTS", "Documents", "folder-documents"),
            ("DOWNLOAD", "Downloads", "folder-download"),
            ("MUSIC", "Music", "folder-music"),
            ("PICTURES", "Pictures", "folder-pictures"),
            ("PUBLICSHARE", "Public", "folder-public"),
            ("TEMPLATES", "Templates", "folder-templates"),
            ("VIDEOS", "Videos", "folder-videos"),
        ];
        let cfg = std::env::var("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|_| home.join(".config"));
        let text = std::fs::read_to_string(cfg.join("user-dirs.dirs")).unwrap_or_default();
        let mut v = vec![(home.clone(), "user-home")];
        for (key, fallback, icon) in defaults {
            let set = text.lines().find_map(|l| l.trim().strip_prefix(&format!("XDG_{key}_DIR=")).map(|p| p.trim_matches('"').replace("$HOME", &home.to_string_lossy())));
            let p = set.map(PathBuf::from).unwrap_or_else(|| home.join(fallback));
            if p != home {
                v.push((p, icon));
            }
        }
        v
    });
    dirs.iter().find(|(p, _)| p == path).map(|(_, i)| *i)
}

/// For a folder-tree name relative to `fs_dir`: the archive on disk it goes through and the path
/// inside it ("" for the archive itself). None for plain files and folders.
fn tree_archive(fs_dir: &Path, rel: &str) -> Option<(PathBuf, String)> {
    let parts: Vec<&str> = rel.split('/').collect();
    let mut acc = fs_dir.to_path_buf();
    for (i, part) in parts.iter().enumerate() {
        acc.push(part);
        if acc.is_file() {
            return (util::openable_inside(part) || util::is_archive_file(&acc)).then(|| (acc.clone(), parts[i + 1..].join("/")));
        }
        if !acc.is_dir() {
            return None;
        }
    }
    None
}

/// Sort: ".." first, folders before files, then by column.
fn sort_rows(rows: &mut [Row], col: i32, asc: bool) {
    rows.sort_by(|a, b| {
        use std::cmp::Ordering as O;
        if a.up != b.up {
            return if a.up { O::Less } else { O::Greater };
        }
        if a.d != b.d {
            return if a.d { O::Less } else { O::Greater };
        }
        let by_name = || {
            let (x, y) = (a.n.to_lowercase(), b.n.to_lowercase());
            natural_cmp(&x, &y)
        };
        let o = match col {
            1 => a.size.cmp(&b.size).then_with(by_name),
            2 => a.packed.cmp(&b.packed).then_with(by_name),
            3 => a.t.to_lowercase().cmp(&b.t.to_lowercase()).then_with(by_name),
            4 => a.mtime.cmp(&b.mtime).then_with(by_name),
            5 => a.c.cmp(&b.c).then_with(by_name),
            _ => by_name(),
        };
        if asc { o } else { o.reverse() }
    });
}

/// Puts the (sorted) entries of each expanded folder right below it, recursively.
fn expand_rows(rows: Vec<Row>, depth: u32, expanded: &std::collections::HashSet<String>, list: &dyn Fn(&str) -> Vec<Row>, col: i32, asc: bool) -> Vec<Row> {
    let mut out = Vec::with_capacity(rows.len());
    for mut r in rows {
        r.depth = depth;
        let open = !r.up && r.kids && expanded.contains(&r.n); // folders, and archives on disk
        r.open = open;
        let name = r.n.clone();
        out.push(r);
        if open && depth < 64 {
            let mut kids = list(&name);
            sort_rows(&mut kids, col, asc);
            out.extend(expand_rows(kids, depth + 1, expanded, list, col, asc));
        }
    }
    out
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", util::group(n as u64), if n == 1 { one } else { many })
}

/// Dolphin-style counts: "7 folders, 8 files (13,9 GiB)". The size is left out when it is unknown
/// (folders on disk only).
fn summary(dirs: usize, files: usize, bytes: u64, size_known: bool) -> String {
    let mut parts = Vec::new();
    if dirs > 0 {
        parts.push(plural(dirs, "folder", "folders"));
    }
    if files > 0 || dirs == 0 {
        parts.push(plural(files, "file", "files"));
    }
    let counts = parts.join(", ");
    if size_known || files > 0 { format!("{counts} ({})", host::format_size(bytes)) } else { counts }
}

fn mounted_volumes() -> Vec<String> {
    let mut v = Vec::new();
    if let Ok(m) = std::fs::read_to_string("/proc/mounts") {
        for line in m.lines() {
            let mut it = line.split_whitespace();
            let (_dev, mp) = (it.next(), it.next().unwrap_or(""));
            let mp = mp.replace("\\040", " ");
            if mp.starts_with("/run/media/") || mp.starts_with("/media/") || mp.starts_with("/mnt/") {
                v.push(mp);
            }
        }
    }
    v
}

fn dir_stats(p: &Path, dirs: &mut usize, files: &mut usize, bytes: &mut u64, budget: &mut usize) {
    if *budget == 0 {
        return;
    }
    *budget -= 1;
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            if let Ok(md) = std::fs::symlink_metadata(e.path()) {
                if md.is_dir() {
                    *dirs += 1;
                    dir_stats(&e.path(), dirs, files, bytes, budget);
                } else {
                    *files += 1;
                    *bytes += md.len();
                }
            }
        }
    }
}

/// Outcome of a background job, applied on the GUI thread.
#[derive(Default)]
struct Outcome {
    ok: bool,
    message: String,
    data: String,
    /// Replace the current archive listing (after modification).
    reload: Option<Opened>,
    /// Open this archive: (archive, display path, start dir, nested, select)
    open: Option<(Opened, String, String, bool, Vec<String>)>,
    refresh: bool,
    password: Option<String>,
    temp: Option<TempWatch>,
    /// an archive listed for the folder tree: (path it was opened as, listing)
    peek: Option<(PathBuf, Opened)>,
    /// close this folder-tree entry again (its archive could not be read)
    untree: Option<String>,
    /// outer archives that changed because a change inside them was written back: new listings
    restack: Vec<Opened>,
    /// an outer archive restored by Undo: show it again, dropping the levels opened inside it
    back_to: Option<Opened>,
}

fn fail(e: OpError) -> Outcome {
    Outcome { ok: false, message: match e { OpError::Cancelled => "cancelled".into(), e => e.to_string() }, ..Default::default() }
}

impl qobject::Backend {
    fn st(self: Pin<&mut Self>) -> &mut State {
        &mut self.rust_mut().get_mut().st
    }

    fn top(&self) -> Option<&Level> {
        self.rust().st.stack.last()
    }

    // ---------- view building ----------

    fn rebuild(mut self: Pin<&mut Self>) {
        // inner archives held in memory live as long as a tab shows them
        {
            let st = &self.rust().st;
            let keep: Vec<&Path> = st.stack.iter().chain(st.tabs.iter().flat_map(|t| t.stack.iter())).map(|lv| lv.arc.path.as_path()).collect();
            crate::core::memarc::retain(&keep);
        }
        if self.rust().st.suppress {
            return;
        }
        let t_start = std::time::Instant::now();
        MIME_NANOS.store(0, Ordering::Relaxed);
        let show_hidden = *self.show_hidden();
        let flat = *self.flat_view();
        let mut rows = Vec::new();
        let (location, title, total, comment, writable, has_pw);
        if let Some(lv) = self.top() {
            let idx: &Index = &lv.arc.index;
            rows.push(Row { n: "..".into(), d: true, up: true, i: "go-up".into(), ..Default::default() });
            let (mut nd, mut nf, mut nb) = (0usize, 0usize, 0u64);
            let entries: Vec<&entry::Entry> = if flat {
                idx.entries.iter().filter(|e| !e.is_dir && entry::is_under(&e.path, &lv.dir)).collect()
            } else {
                idx.children(&lv.dir).iter().map(|&i| &idx.entries[i]).collect()
            };
            for e in entries {
                let name = if flat {
                    if lv.dir.is_empty() { e.path.clone() } else { e.path[lv.dir.len() + 1..].to_string() }
                } else {
                    entry::base(&e.path).to_string()
                };
                if e.is_dir { nd += 1 } else { nf += 1; nb += e.size }
                rows.push(arc_row(idx, e, name));
            }
            location = if lv.dir.is_empty() { lv.display.clone() } else { format!("{}/{}", lv.display, lv.dir) };
            title = format!("{} - Koffer", lv.arc.name());
            total = {
                let t = summary(nd, nf, nb, true);
                let parts = ops::volume_set(&lv.arc.path).len();
                if parts > 1 { format!("{t}  ·  {parts} volumes") } else { t }
            };
            comment = lv.arc.props.comment.clone();
            writable = ops::writer_for(&lv.arc.path) != ops::Tool::None;
            has_pw = lv.arc.password.is_some();
        } else {
            let dir = self.rust().st.fs_dir.clone();
            if dir.parent().is_some() {
                rows.push(Row { n: "..".into(), d: true, up: true, i: "go-up".into(), ..Default::default() });
            }
            let (mut nd, mut nf, mut nb) = (0usize, 0usize, 0u64);
            for r in fs_rows(&dir, "", show_hidden) {
                if r.d { nd += 1 } else { nf += 1; nb += r.size }
                rows.push(r);
            }
            location = dir.to_string_lossy().to_string();
            let dname = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "/".into());
            title = format!("{dname} - Koffer");
            total = summary(nd, nf, nb, false);
            comment = String::new();
            writable = false;
            has_pw = ops::default_password().is_some();
        }
        // quick filter: plain text matches anywhere (case-insensitive), * and ? are wildcards
        let mut filter = self.filter().to_string();
        if !filter.is_empty() && self.rust().st.filter_loc != location {
            filter.clear();
        }
        let total = if filter.is_empty() {
            total
        } else {
            let all = rows.iter().filter(|r| !r.up).count();
            let pat = filter.to_lowercase();
            let wild = pat.contains('*') || pat.contains('?');
            rows.retain(|r| r.up || if wild { util::wildcard(&pat, &r.n) } else { r.n.to_lowercase().contains(&pat) });
            let shown = rows.iter().filter(|r| !r.up).count();
            format!("{} of {} items match \"{}\"", util::group(shown as u64), util::group(all as u64), filter)
        };
        let t_rows = t_start.elapsed();
        // sort: ".." first, folders before files, then by column
        let col = *self.sort_column();
        let asc = *self.sort_ascending();
        sort_rows(&mut rows, col, asc);
        // Details view tree: expanded folders show their entries right below them
        if self.rust().st.expand_loc != location {
            let st = self.as_mut().st();
            st.expanded.clear();
            st.tree_arcs.clear();
            st.expand_loc = location.clone();
        }
        // flat view only applies inside archives; folders on disk still open in place
        let flat_here = flat && self.top().is_some();
        if !flat_here && filter.is_empty() && !self.rust().st.expanded.is_empty() {
            let expanded = self.rust().st.expanded.clone();
            let list = |rel: &str| -> Vec<Row> {
                match self.top() {
                    Some(lv) => {
                        let idx = &lv.arc.index;
                        let dir = if lv.dir.is_empty() { rel.to_string() } else { format!("{}/{rel}", lv.dir) };
                        idx.children(&dir).iter().map(|&i| &idx.entries[i]).map(|e| arc_row(idx, e, format!("{rel}/{}", entry::base(&e.path)))).collect()
                    }
                    None => match tree_archive(&self.rust().st.fs_dir, rel) {
                        // inside an archive opened in the tree: its listing, once it has been read
                        Some((ap, inner)) => match self.rust().st.tree_arcs.get(&ap) {
                            Some(arc) => {
                                let idx = &arc.index;
                                idx.children(&inner)
                                    .iter()
                                    .map(|&i| &idx.entries[i])
                                    .map(|e| {
                                        let mut r = Row { inner: true, ..arc_row(idx, e, format!("{rel}/{}", entry::base(&e.path))) };
                                        if e.is_dir {
                                            r.s = plural(idx.children(&e.path).len(), "item", "items"); // like the folders on disk
                                        }
                                        r
                                    })
                                    .collect()
                            }
                            None => Vec::new(),
                        },
                        None => fs_rows(&self.rust().st.fs_dir.join(rel), rel, show_hidden),
                    },
                }
            };
            rows = expand_rows(rows, 0, &expanded, &list, col, asc);
        }
        let in_archive = self.top().is_some();
        let t_sorted = t_start.elapsed();
        let n = rows.len() as i32;
        self.as_mut().begin_reset_model();
        let index: std::collections::HashMap<String, usize> = rows.iter().enumerate().filter(|(_, r)| !r.up).map(|(i, r)| (r.n.clone(), i)).collect();
        self.as_mut().st().view = rows;
        self.as_mut().st().view_index = index;
        self.as_mut().end_reset_model();
        self.as_mut().set_count(n);
        if trace_on() {
            eprintln!(
                "trace rebuild: {n} rows, build {:?} (mime/icon {:?}), sort {:?}, model reset {:?}",
                t_rows,
                std::time::Duration::from_nanos(MIME_NANOS.load(Ordering::Relaxed)),
                t_sorted - t_rows,
                t_start.elapsed() - t_sorted
            );
        }
        self.as_mut().set_in_archive(in_archive);
        self.as_mut().set_writable(writable);
        self.as_mut().set_location(q(&location));
        self.as_mut().note_visit();
        self.as_mut().set_title(q(&title));
        self.as_mut().set_total_text(q(&total));
        self.as_mut().set_comment(q(&comment));
        self.as_mut().set_has_password(has_pw);
        if self.filter().to_string() != filter {
            self.as_mut().set_filter(q(&filter));
        }
        self.as_mut().publish_tabs();
    }

    fn select(mut self: Pin<&mut Self>, names: &[String]) {
        if self.rust().st.suppress {
            return;
        }
        let j = serde_json::to_string(names).unwrap_or_default();
        self.as_mut().select_names(q(j));
    }

    fn set_fs_dir(mut self: Pin<&mut Self>, dir: PathBuf, select: Vec<String>) {
        {
            let st = self.as_mut().st();
            st.stack.clear();
            st.fs_dir = dir.clone();
            st.settings["lastDir"] = json!(dir.to_string_lossy());
        }
        self.as_mut().rebuild();
        self.select(&select);
    }

    fn row(&self, name: &str) -> Option<&Row> {
        let st = &self.rust().st;
        st.view_index.get(name).and_then(|&i| st.view.get(i))
    }

    fn resolve_fs(&self, name: &str) -> PathBuf {
        if name.starts_with('/') {
            PathBuf::from(name)
        } else {
            self.rust().st.fs_dir.join(name)
        }
    }

    fn arc_path_of(&self, name: &str) -> String {
        match self.row(name) {
            Some(r) => r.path.clone(),
            None => self.top().map(|lv| entry::join(&lv.dir, name)).unwrap_or_default(),
        }
    }

    // ---------- job machinery ----------

    /// Queues a job; it starts as soon as its lane (heavy or light) is free.
    fn spawn_job<F>(mut self: Pin<&mut Self>, kind: &str, title: String, heading: String, work: F)
    where
        F: FnOnce(&Ctx) -> Outcome + Send + 'static,
    {
        let id = {
            let st = self.as_mut().st();
            st.next_job += 1;
            st.next_job
        };
        let tab = self.rust().st.tab_id();
        self.as_mut().st().queue.push_back(Pending { id, tab, kind: kind.to_string(), title, heading, work: Box::new(work) });
        self.as_mut().pump();
        self.as_mut().update_focus();
    }

    /// Starts every queued job whose lane is free, in queue order.
    fn pump(mut self: Pin<&mut Self>) {
        loop {
            let st = &self.rust().st;
            let heavy_busy = st.jobs.iter().any(|j| j.heavy);
            let light_busy = st.jobs.iter().any(|j| !j.heavy);
            let Some(pos) = st.queue.iter().position(|p| if HEAVY.contains(&p.kind.as_str()) { !heavy_busy } else { !light_busy }) else { break };
            let p = self.as_mut().st().queue.remove(pos).unwrap();
            self.as_mut().start_job(p);
        }
    }

    fn start_job(mut self: Pin<&mut Self>, p: Pending) {
        let id = p.id;
        let use_wallet = self.rust().st.settings["kwallet"].as_bool().unwrap_or(false);
        let wallet_tried = Mutex::new(std::collections::HashSet::<String>::new());
        let (tx, rx) = channel::<Answer>();
        let rx = Arc::new(Mutex::new(rx));
        let thread = self.qt_thread();
        let (t1, t2, t3, t4) = (self.qt_thread(), self.qt_thread(), self.qt_thread(), self.qt_thread());
        let (rx2, rx3) = (rx.clone(), rx.clone());
        let lock = self.rust().st.question_lock.clone();
        let (lock2, lock3) = (lock.clone(), lock.clone());
        let ctx = Ctx::new(
            Box::new(move |pct, file| {
                let file = file.to_string();
                let _ = t1.queue(move |b: Pin<&mut qobject::Backend>| b.job_progress(id, pct, &file));
            }),
            Box::new(move |archive, wrong| {
                // a password saved in KWallet is tried once per archive before asking
                if use_wallet && !Path::new(archive).starts_with(util::temp_root()) && wallet_tried.lock().map(|mut t| t.insert(archive.to_string())).unwrap_or(false) {
                    let saved = host::wallet_read(archive);
                    if !saved.is_empty() {
                        return Some(saved);
                    }
                }
                let _turn = lock.lock();
                let archive = archive.to_string();
                let _ = t2.queue(move |mut b: Pin<&mut qobject::Backend>| {
                    b.as_mut().st().asking = Some(id);
                    b.as_mut().password_needed(q(&archive), wrong)
                });
                match recv(&rx) {
                    Some(Answer::Password(p)) => p,
                    _ => None,
                }
            }),
            Box::new(move |c: &Conflict| {
                let _turn = lock2.lock();
                let info = serde_json::to_string(c).unwrap_or_default();
                let _ = t3.queue(move |mut b: Pin<&mut qobject::Backend>| {
                    b.as_mut().st().asking = Some(id);
                    b.as_mut().conflict(q(&info))
                });
                match recv(&rx2) {
                    Some(Answer::Conflict(ch, name)) => (ch, name),
                    _ => (Choice::Cancel, None),
                }
            }),
        )
        .with_confirm(Box::new(move |title: &str, lines: &[String]| {
            let _turn = lock3.lock();
            let info = json!({"title": title, "lines": lines}).to_string();
            let _ = t4.queue(move |mut b: Pin<&mut qobject::Backend>| {
                b.as_mut().st().asking = Some(id);
                b.as_mut().confirm_needed(q(&info))
            });
            matches!(recv(&rx3), Some(Answer::Confirm(true)))
        }));
        let slot = JobSlot {
            id,
            tab: p.tab,
            heavy: HEAVY.contains(&p.kind.as_str()),
            kind: p.kind.clone(),
            title: p.title,
            heading: p.heading,
            tx,
            cancel: ctx.cancel.clone(),
            pause: ctx.paused.clone(),
            background: ctx.background.clone(),
            meter: ctx.meter.clone(),
            started: std::time::Instant::now(),
            view: None,
            tray_off: false,
            remember: None,
            progress: 0,
            file: String::new(),
            paused: false,
        };
        self.as_mut().st().jobs.push(slot);
        let kind = p.kind;
        let work = p.work;
        std::thread::spawn(move || {
            let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&ctx)))
                .unwrap_or_else(|_| Outcome { message: "Internal error".into(), ..Default::default() });
            let msgs = ctx.messages();
            let _ = thread.queue(move |b: Pin<&mut qobject::Backend>| b.finish_job(id, &kind, out, msgs));
        });
    }

    /// The job whose progress the progress window shows: the running heavy job, else the first one.
    fn focus_id(&self) -> Option<u64> {
        let jobs = &self.rust().st.jobs;
        jobs.iter().find(|j| j.heavy).or_else(|| jobs.first()).map(|j| j.id)
    }

    /// Mirrors the focused job into the QML properties and publishes the jobs list.
    fn update_focus(mut self: Pin<&mut Self>) {
        let focus = self.focus_id();
        let st = &self.rust().st;
        let (title, heading, file, progress, paused, rate) = match focus.and_then(|id| st.jobs.iter().find(|j| j.id == id)) {
            Some(j) => (j.title.clone(), j.heading.clone(), j.file.clone(), j.progress as i32, j.paused, j.rate()),
            None => (String::new(), String::new(), String::new(), 0, false, None),
        };
        let mut list: Vec<Value> = st
            .jobs
            .iter()
            .map(|j| {
                json!({"id": j.id, "title": j.title, "file": j.file, "progress": j.progress, "speed": j.rate().map(speed_text).unwrap_or_default(),
                       "state": if j.paused { "paused" } else { "running" }, "heavy": j.heavy})
            })
            .collect();
        list.extend(st.queue.iter().map(|p| json!({"id": p.id, "title": p.title, "file": "", "progress": 0, "state": "queued", "heavy": HEAVY.contains(&p.kind.as_str())})));
        let busy = !st.jobs.is_empty();
        self.as_mut().set_job_title(q(&title));
        self.as_mut().set_job_heading(q(&heading));
        self.as_mut().set_job_file(q(&file));
        self.as_mut().set_job_speed(q(rate.map(speed_text).unwrap_or_default()));
        self.as_mut().set_job_eta(rate.and_then(|r| r.eta_secs).map_or(-1, |s| s.min(i32::MAX as u64) as i32));
        self.as_mut().set_progress(progress);
        self.as_mut().set_paused(paused);
        self.as_mut().set_jobs(q(Value::Array(list).to_string()));
        self.as_mut().set_busy(busy);
    }

    fn job_progress(mut self: Pin<&mut Self>, id: u64, pct: u32, file: &str) {
        let Some(j) = self.as_mut().st().jobs.iter_mut().find(|j| j.id == id) else { return };
        j.progress = pct;
        if !file.is_empty() {
            j.file = file.to_string();
        }
        self.as_mut().tray_update(id, pct, file);
        self.as_mut().update_focus();
    }

    /// Mirrors progress of long jobs into Plasma's system tray (after they have run for a second).
    fn tray_update(mut self: Pin<&mut Self>, id: u64, pct: u32, file: &str) {
        let enabled = self.rust().st.settings["trayProgress"].as_bool().unwrap_or(true);
        let Some(j) = self.as_mut().st().jobs.iter_mut().find(|j| j.id == id) else { return };
        if !enabled || j.tray_off || !TRACKED.contains(&j.kind.as_str()) {
            return;
        }
        if j.view.is_none() {
            if j.started.elapsed().as_millis() < 1000 {
                return;
            }
            let path = host::jobview_start(&j.title, "package-x-generic", id, tray_button);
            if path.is_empty() {
                j.tray_off = true; // no tracker running: don't ask again for this job
                return;
            }
            j.view = Some(path);
        }
        if let Some(view) = &j.view {
            // "0:02 spent, about 0:31 left", like the progress window
            let spent = j.started.elapsed().as_secs();
            let mut time = format!("{} spent", clock(spent));
            let rate = j.rate();
            if (1..100).contains(&pct) && !j.paused {
                let left = rate.and_then(|r| r.eta_secs).unwrap_or(spent * u64::from(100 - pct) / u64::from(pct));
                time += &format!(", about {} left", clock(left));
            }
            host::jobview_update(view, pct, file, &time);
            // Plasma shows the speed next to the progress; 0 hides it while paused or stalled
            host::jobview_speed(view, rate.filter(|_| !j.paused).map_or(0, |r| r.bytes_per_sec as u64));
        }
        *TRAY_THREAD.lock().unwrap() = Some(self.qt_thread());
    }

    /// Whether the job the progress window would show is shown by Plasma's job notification
    /// instead (setting on, tracker running, a kind of job it tracks).
    /// Saves a window as a PNG (used by `koffer --screenshots`).
    ///
    /// # Safety
    /// `window` is a live window handed over by QML (or null).
    pub unsafe fn save_window_image(&self, window: *mut qobject::QQuickWindow, path: &QString) -> bool {
        if window.is_null() {
            return false;
        }
        let image = Pin::new_unchecked(&mut *window).grab_window();
        // ImageRef is the same C++ QImage
        let image = &*(&image as *const cxx_qt_lib::QImage).cast::<qobject::ImageRef>();
        image.save_image(path, c"PNG".as_ptr(), -1)
    }

    pub fn tray_covers_focus(&self) -> bool {
        let st = &self.rust().st;
        let enabled = st.settings["trayProgress"].as_bool().unwrap_or(true);
        let Some(j) = self.focus_id().and_then(|id| st.jobs.iter().find(|j| j.id == id)) else { return false };
        enabled && !j.tray_off && TRACKED.contains(&j.kind.as_str()) && host::jobview_available()
    }

    /// Starts / updates the notifications of running jobs (called every second while busy, so the
    /// time and jobs that report little progress stay current).
    pub fn tray_refresh(mut self: Pin<&mut Self>) {
        let jobs: Vec<(u64, u32, String)> = self.rust().st.jobs.iter().map(|j| (j.id, j.progress, j.file.clone())).collect();
        for (id, pct, file) in jobs {
            self.as_mut().tray_update(id, pct, &file);
        }
        // the speed goes away when a job stalls, even if it reports nothing new
        self.as_mut().update_focus();
    }

    /// A button in a job notification: 0 cancel, 1 pause, 2 resume.
    fn tray_action(mut self: Pin<&mut Self>, id: u64, action: i32) {
        if action == 0 {
            self.cancel_job_id(id as i32);
            return;
        }
        let paused = action == 1;
        if let Some(j) = self.as_mut().st().jobs.iter_mut().find(|j| j.id == id) {
            j.pause.store(paused, Ordering::Relaxed);
            j.paused = paused;
            if let Some(view) = &j.view {
                host::jobview_suspend(view, paused);
            }
        }
        self.as_mut().update_focus();
    }

    fn finish_job(mut self: Pin<&mut Self>, id: u64, kind: &str, out: Outcome, msgs: Vec<String>) {
        let mut out = out;
        let origin = self.rust().st.jobs.iter().find(|j| j.id == id).map(|j| j.tab).unwrap_or_else(|| self.rust().st.tab_id());
        let job_title = self.rust().st.jobs.iter().find(|j| j.id == id).map(|j| j.title.clone()).unwrap_or_default();
        let slot = {
            let st = self.as_mut().st();
            if st.asking == Some(id) {
                st.asking = None;
            }
            st.jobs.iter().position(|j| j.id == id).map(|i| st.jobs.remove(i))
        };
        if let Some(slot) = slot {
            if let (Some((archive, pw)), true) = (slot.remember, out.ok) {
                if host::wallet_write(&archive, &pw) {
                    let st = self.as_mut().st();
                    st.settings["kwallet"] = json!(true);
                    store_settings(&st.settings);
                } else {
                    self.as_mut().error(q("The password could not be saved in KWallet."));
                }
            }
            if let Some(view) = slot.view {
                let err = if out.ok || out.message == "cancelled" { String::new() } else { out.message.clone() };
                host::jobview_finish(&view, &err);
            }
        }
        // apply the result to the tab the job was started from, without redrawing the shown tab
        let back = self.rust().st.active;
        let origin_idx = self.rust().st.tabs.iter().position(|t| t.id == origin);
        let elsewhere = origin != self.rust().st.tab_id();
        if elsewhere {
            match origin_idx {
                Some(i) => {
                    let st = self.as_mut().st();
                    st.store_active();
                    st.load_active(i);
                    st.suppress = true;
                }
                None => {
                    // that tab was closed meanwhile
                    out.open = None;
                    out.reload = None;
                }
            }
        }
        if let Some(pw) = out.password.clone() {
            if let Some(lv) = self.as_mut().st().stack.last_mut() {
                lv.arc.password = Some(pw);
            }
        }
        if let Some((path, arc)) = out.peek.take() {
            self.as_mut().st().tree_arcs.insert(path, arc);
            self.as_mut().rebuild();
        }
        if let Some(name) = out.untree.take() {
            let inside = format!("{name}/");
            self.as_mut().st().expanded.retain(|e| e != &name && !e.starts_with(&inside));
            self.as_mut().rebuild();
        }
        if let Some((arc, display, dir, nested, select)) = out.open {
            if !nested {
                // File > Recent archives: newest first, at most 10
                let st = self.as_mut().st();
                let mut rec: Vec<Value> = st.settings["recentArchives"].as_array().cloned().unwrap_or_default();
                rec.retain(|v| v.as_str() != Some(display.as_str()));
                rec.insert(0, json!(display));
                rec.truncate(10);
                st.settings["recentArchives"] = Value::Array(rec);
                store_settings(&st.settings);
            }
            {
                let st = self.as_mut().st();
                if !nested {
                    st.stack.clear();
                    if let Some(p) = arc.path.parent() {
                        st.fs_dir = p.to_path_buf();
                    }
                }
                st.stack.push(Level { arc, dir, display });
            }
            self.as_mut().rebuild();
            self.as_mut().select(&select);
        }
        if let Some(arc) = out.reload {
            let same = self.top().map(|lv| lv.arc.path == arc.path).unwrap_or(false);
            if same {
                let st = self.as_mut().st();
                let lv = st.stack.last_mut().unwrap();
                let pw = lv.arc.password.clone();
                lv.arc = arc;
                if lv.arc.password.is_none() {
                    lv.arc.password = pw;
                }
                if !lv.dir.is_empty() && !lv.arc.index.is_dir(&lv.dir) {
                    lv.dir.clear();
                }
            }
            self.as_mut().rebuild();
        }
        if !out.restack.is_empty() || out.back_to.is_some() {
            let st = self.as_mut().st();
            for a in out.restack {
                if let Some(lv) = st.stack.iter_mut().find(|lv| lv.arc.path == a.path) {
                    let pw = lv.arc.password.take();
                    lv.arc = a;
                    lv.arc.password = lv.arc.password.take().or(pw);
                }
            }
            if let Some(a) = out.back_to {
                if let Some(i) = st.stack.iter().position(|lv| lv.arc.path == a.path) {
                    st.stack.truncate(i + 1);
                    let lv = &mut st.stack[i];
                    let pw = lv.arc.password.take();
                    lv.arc = a;
                    lv.arc.password = lv.arc.password.take().or(pw);
                    if !lv.dir.is_empty() && !lv.arc.index.is_dir(&lv.dir) {
                        lv.dir.clear();
                    }
                }
            }
            self.as_mut().rebuild();
        }
        if out.refresh {
            self.as_mut().rebuild();
        }
        if let Some(tw) = out.temp {
            self.as_mut().watch_temp(tw);
        }
        if elsewhere && origin_idx.is_some() {
            let st = self.as_mut().st();
            st.store_active();
            st.load_active(back);
            st.suppress = false;
            self.as_mut().publish_tabs();
        }
        let data = if out.data.is_empty() { serde_json::to_string(&msgs).unwrap_or_default() } else { out.data };
        let message = if !out.ok && out.message.is_empty() { "Operation failed".to_string() } else { out.message };
        let message = if !msgs.is_empty() && out.ok && message.is_empty() { String::new() } else { message };
        if !matches!(kind, "view" | "external" | "info" | "reload") {
            crate::core::log::record("gui", kind, &job_title, out.ok, &message, &msgs);
        }
        // start what was waiting before telling QML, so `busy` stays true when more work follows
        self.as_mut().pump();
        self.as_mut().update_focus();
        self.as_mut().job_finished(q(kind), out.ok, q(&message), q(&data));
    }

    fn watch_temp(mut self: Pin<&mut Self>, tw: TempWatch) {
        let id = {
            let st = self.as_mut().st();
            st.temps.push(tw);
            st.temps.len() - 1
        };
        let file = self.rust().st.temps[id].file.clone();
        let archive = util::file_name_of(&self.rust().st.temps[id].archive);
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let stamp = |p: &Path| std::fs::metadata(p).ok().and_then(|m| m.modified().ok());
            let mut last = stamp(&file);
            loop {
                std::thread::sleep(std::time::Duration::from_millis(1500));
                if !file.parent().map(|p| p.exists()).unwrap_or(false) {
                    break;
                }
                let now = stamp(&file);
                if now.is_some() && now != last {
                    last = now;
                    let info = json!({"id": id, "name": util::file_name_of(&file), "archive": archive}).to_string();
                    if thread.queue(move |mut b: Pin<&mut qobject::Backend>| b.as_mut().temp_modified(q(&info))).is_err() {
                        break;
                    }
                }
            }
        });
    }

    /// Fresh listing of `path` after it was changed. An archive opened inside another one is first
    /// written back into it (and so on up to the real file); those outer listings are renewed too.
    fn reload_outcome(ctx: &Ctx, path: &Path, pw: Option<String>, message: String) -> Outcome {
        let (written, problem) = match ops::write_back(ctx, path) {
            Ok(w) => (w, None),
            Err(e) => (vec![], Some(e.to_string())),
        };
        // (the levels keep the passwords they were opened with)
        let restack = written.iter().filter_map(|p| ops::open(ctx, p).ok()).collect();
        match ops::open(ctx, path) {
            Ok(mut a) => {
                if a.password.is_none() {
                    a.password = pw;
                }
                match problem {
                    Some(m) => Outcome { ok: false, message: m, reload: Some(a), ..Default::default() },
                    None => Outcome { ok: true, message, reload: Some(a), restack, ..Default::default() },
                }
            }
            Err(e) => fail(e),
        }
    }

    /// Opens `path` as an archive in the background. `nested` pushes it on the stack.
    fn open_archive(self: Pin<&mut Self>, path: PathBuf, display: String, dir: String, nested: bool, select: Vec<String>) {
        // any part of a volume set opens from its first part
        let first = ops::first_volume(&path);
        let display = if first != path && !nested { first.to_string_lossy().to_string() } else { display };
        let path = first;
        let name = util::file_name_of(&path);
        self.spawn_job("open", "Opening archive".into(), format!("Reading {name}"), move |ctx| match ops::open(ctx, &path) {
            Ok(a) => {
                let dir = if a.index.is_dir(&dir) { dir } else { String::new() };
                Outcome { ok: true, open: Some((a, display, dir, nested, select)), ..Default::default() }
            }
            Err(e) => fail(e),
        });
    }
}

fn recv(rx: &Arc<Mutex<Receiver<Answer>>>) -> Option<Answer> {
    rx.lock().ok()?.recv().ok()
}

fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut ai, mut bi) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, _) => return std::cmp::Ordering::Less,
            (_, None) => return std::cmp::Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let na: String = std::iter::from_fn(|| ai.next_if(|c| c.is_ascii_digit())).collect();
                let nb: String = std::iter::from_fn(|| bi.next_if(|c| c.is_ascii_digit())).collect();
                let o = na.trim_start_matches('0').len().cmp(&nb.trim_start_matches('0').len()).then(na.trim_start_matches('0').cmp(nb.trim_start_matches('0')));
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(&y);
                }
                ai.next();
                bi.next();
            }
        }
    }
}

impl qobject::Backend {
    pub fn startup(mut self: Pin<&mut Self>) -> QString {
        self.as_mut().st().ensure_tab();
        let mut req = STARTUP.get().cloned().unwrap_or(json!({"mode": "browse"}));
        // test hook: quit on our own after N ms, through the normal quit path (session is saved)
        if let Some(ms) = std::env::var("KOFFER_EXIT_AFTER_MS").ok().and_then(|v| v.parse::<u64>().ok()) {
            req["exitAfterMs"] = json!(ms);
            // with KOFFER_SCREENSHOT=file.png the window is saved there just before quitting
            if let Ok(shot) = std::env::var("KOFFER_SCREENSHOT") {
                req["screenshot"] = json!(shot);
            }
            // and KOFFER_EXPAND=a,b/c opens those folders in the Details view tree first
            // KOFFER_SCROLL_END=1 scrolls the list to its end before the screenshot
            // (KOFFER_SCROLL_END=key: by selecting the last row, like pressing End)
            if let Ok(how) = std::env::var("KOFFER_SCROLL_END") {
                req["scrollEnd"] = json!(how);
            }
            if let Ok(exp) = std::env::var("KOFFER_EXPAND") {
                req["expand"] = json!(exp.split(',').filter(|x| !x.is_empty()).collect::<Vec<_>>());
            }
        }
        // opt-in session restore: only for a plain launch, and only locations that still exist
        let s = &self.rust().st.settings;
        if req["mode"] == "browse" && req["path"].is_null() && s["restoreSession"].as_bool().unwrap_or(false) {
            let tabs: Vec<Value> = s["session"].as_array().cloned().unwrap_or_default().into_iter().filter(|p| p.as_str().map(location_exists).unwrap_or(false)).collect();
            if !tabs.is_empty() {
                let active = (s["sessionActive"].as_u64().unwrap_or(0) as usize).min(tabs.len() - 1);
                req["session"] = Value::Array(tabs);
                req["sessionActive"] = json!(active);
            }
        }
        // A plain launch always starts in the home folder; a path argument (archive or folder) wins.
        let home = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/".into()));
        let start = match req["path"].as_str() {
            Some(p) => expand(p),
            None => home,
        };
        if start.is_file() {
            let parent = start.parent().map(|p| p.to_path_buf()).unwrap_or_default();
            self.as_mut().set_fs_dir(parent, vec![]);
            if req["mode"] == "browse" {
                let display = start.to_string_lossy().to_string();
                self.as_mut().open_archive(start, display, String::new(), false, vec![]);
            }
        } else {
            self.as_mut().set_fs_dir(if start.is_dir() { start } else { PathBuf::from("/") }, vec![]);
        }
        q(req.to_string())
    }

    pub fn navigate(mut self: Pin<&mut Self>, path: &QString) {
        let raw = path.to_string();
        let target = expand(&raw);
        // inside the currently open archive?
        if let Some(lv) = self.top() {
            let disp = lv.display.clone();
            if raw == disp || raw.starts_with(&format!("{disp}/")) {
                let inner = entry::normalize(&raw[disp.len()..]);
                if lv.arc.index.is_dir(&inner) {
                    self.as_mut().st().stack.last_mut().unwrap().dir = inner;
                    self.as_mut().rebuild();
                    return;
                }
            }
        }
        if target.is_dir() {
            self.set_fs_dir(target, vec![]);
            return;
        }
        // find an archive file along the path: /x/a.zip/inner/dir
        let mut probe = target.clone();
        loop {
            if probe.is_file() {
                let inner = target.strip_prefix(&probe).map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                let display = probe.to_string_lossy().to_string();
                self.open_archive(probe, display, entry::normalize(&inner), false, vec![]);
                return;
            }
            if !probe.pop() {
                break;
            }
        }
        self.as_mut().error(q(format!("Cannot find \"{raw}\"")));
    }

    pub fn activate(mut self: Pin<&mut Self>, name: &QString) -> QString {
        let name = name.to_string();
        if name == ".." {
            self.go_up();
            return q("{}");
        }
        if let Some(lv) = self.top() {
            let path = self.arc_path_of(&name);
            if lv.arc.index.is_dir(&path) {
                self.as_mut().st().stack.last_mut().unwrap().dir = path;
                self.as_mut().rebuild();
                self.select(&[]);
                return q("{}");
            }
            if util::looks_like_archive(&name) {
                self.open_inside(&q(&name));
                return q("{}");
            }
            self.start_open_external(&q(&name));
            return q("{}");
        }
        if let Some((ap, inner)) = self.tree_inner(&name) {
            // an entry shown inside an archive in the folder tree: open the archive there
            let is_dir = self.rust().st.tree_arcs.get(&ap).map(|a| a.index.is_dir(&inner)).unwrap_or(true);
            let (dir, select) = if is_dir { (inner, vec![]) } else { (entry::parent(&inner).to_string(), vec![entry::base(&inner).to_string()]) };
            let display = ap.to_string_lossy().to_string();
            self.open_archive(ap, display, dir, false, select);
            return q("{}");
        }
        let p = self.resolve_fs(&name);
        if p.is_dir() {
            self.set_fs_dir(p, vec![]);
            return q("{}");
        }
        if util::is_archive_file(&p) {
            let display = p.to_string_lossy().to_string();
            self.open_archive(p, display, String::new(), false, vec![]);
            return q("{}");
        }
        q(json!({"action": "external", "url": file_url(&p)}).to_string())
    }

    /// Opens a file as an archive, whatever its type (WinRAR's Ctrl+PgDn): disk images,
    /// installers, packages, Office documents, AppImages. Inside an archive it opens nested.
    pub fn open_inside(self: Pin<&mut Self>, name: &QString) {
        let name = name.to_string();
        if name == ".." {
            return;
        }
        if let Some(lv) = self.top() {
            let path = self.arc_path_of(&name);
            if lv.arc.index.is_dir(&path) {
                self.activate(&q(&name));
                return;
            }
            {
                // nested archive: read into memory (ZIP, tar) or extract to temp, and open it on top of the stack
                let mut arc = lv.arc.clone();
                let display = format!("{}/{}", lv.display, path);
                let p2 = path.clone();
                let label = entry::base(&path).to_string();
                self.spawn_job("open", "Opening archive".into(), format!("Reading {label}"), move |ctx| {
                    match ops::open_nested(ctx, &mut arc, &p2) {
                        Ok((a, _)) => Outcome { ok: true, open: Some((a, display, String::new(), true, vec![])), password: arc.password, ..Default::default() },
                        Err(e) => fail(e),
                    }
                });
            }
            return;
        }
        if self.tree_inner(&name).is_some() {
            self.activate(&q(&name));
            return;
        }
        let p = self.resolve_fs(&name);
        if p.is_dir() {
            self.set_fs_dir(p, vec![]);
        } else if p.is_file() {
            let display = p.to_string_lossy().to_string();
            self.open_archive(p, display, String::new(), false, vec![]);
        }
    }

    pub fn go_up(mut self: Pin<&mut Self>) {
        if let Some(lv) = self.top() {
            if !lv.dir.is_empty() {
                let old = entry::base(&lv.dir).to_string();
                let parent = entry::parent(&lv.dir).to_string();
                self.as_mut().st().stack.last_mut().unwrap().dir = parent;
                self.as_mut().rebuild();
                self.select(&[old]);
                return;
            }
            let lv = self.as_mut().st().stack.pop().unwrap();
            if let Some(parent) = self.top() {
                let _ = parent;
                let sel = entry::base(&lv.display).to_string();
                self.as_mut().rebuild();
                self.select(&[sel]);
            } else {
                let dir = lv.arc.path.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("/"));
                self.set_fs_dir(dir, vec![lv.arc.name()]);
            }
            return;
        }
        let dir = self.rust().st.fs_dir.clone();
        if let Some(parent) = dir.parent() {
            let old = util::file_name_of(&dir);
            self.set_fs_dir(parent.to_path_buf(), vec![old]);
        }
    }

    pub fn refresh(mut self: Pin<&mut Self>) {
        if let Some(lv) = self.top() {
            if lv.arc.path.starts_with(util::temp_root()) {
                self.rebuild();
                return;
            }
            let (path, pw) = (lv.arc.path.clone(), lv.arc.password.clone());
            self.spawn_job("reload", "Reading archive".into(), format!("Reading {}", util::file_name_of(&path)), move |ctx| Self::reload_outcome(ctx, &path, pw, String::new()));
        } else {
            self.as_mut().rebuild();
        }
    }

    pub fn set_sort(mut self: Pin<&mut Self>, column: i32) {
        if *self.sort_column() == column {
            let a = !*self.sort_ascending();
            self.as_mut().set_sort_ascending(a);
        } else {
            self.as_mut().set_sort_column(column);
            self.as_mut().set_sort_ascending(true);
        }
        self.rebuild();
    }

    pub fn toggle_hidden(mut self: Pin<&mut Self>) {
        let v = !*self.show_hidden();
        self.as_mut().set_show_hidden(v);
        self.as_mut().st().settings["showHidden"] = json!(v);
        store_settings(&self.rust().st.settings);
        self.rebuild();
    }

    pub fn toggle_flat(mut self: Pin<&mut Self>) {
        let v = !*self.flat_view();
        self.as_mut().set_flat_view(v);
        self.as_mut().st().settings["flatView"] = json!(v);
        store_settings(&self.rust().st.settings);
        self.rebuild();
    }

    pub fn selection_text(&self, names: &QString) -> QString {
        let names = names_of(names);
        if names.is_empty() {
            return q("");
        }
        let (mut d, mut f, mut b) = (0usize, 0usize, 0u64);
        for n in &names {
            if let Some(r) = self.row(n) {
                if r.d {
                    d += 1;
                    if self.top().is_some() {
                        b += r.size;
                    }
                } else {
                    f += 1;
                    b += r.size;
                }
            }
        }
        let size_known = self.top().is_some() || f > 0;
        if names.len() == 1 {
            // one item: its name, like Dolphin
            let n = &names[0];
            return q(if size_known { format!("{n} ({})", host::format_size(b)) } else { n.clone() });
        }
        let counts = summary(d, f, b, size_known);
        q(match counts.split_once(" (") {
            Some((c, size)) => format!("{c} selected ({size}"),
            None => format!("{counts} selected"),
        })
    }

    pub fn path_choices(&self) -> QString {
        let mut v: Vec<Value> = Vec::new();
        let cur = self.rust().st.fs_dir.clone();
        let mut anc: Vec<PathBuf> = cur.ancestors().map(|p| p.to_path_buf()).collect();
        anc.reverse();
        for (depth, p) in anc.iter().enumerate() {
            v.push(json!({"path": p.to_string_lossy(), "label": if p.as_os_str() == "/" { "/".to_string() } else { util::file_name_of(p) }, "depth": depth, "icon": "folder"}));
        }
        if let Some(lv) = self.top() {
            v.push(json!({"path": lv.display, "label": util::file_name_of(Path::new(&lv.display)), "depth": anc.len(), "icon": "package-x-generic"}));
        }
        let home = std::env::var("HOME").unwrap_or_default();
        v.push(json!({"path": home, "label": "Home", "depth": 0, "icon": "user-home", "separator": true}));
        v.push(json!({"path": "/", "label": "Root (/)", "depth": 0, "icon": "drive-harddisk"}));
        for m in mounted_volumes() {
            v.push(json!({"path": m, "label": util::file_name_of(Path::new(&m)), "depth": 0, "icon": "drive-removable-media"}));
        }
        q(Value::Array(v).to_string())
    }

    /// Auto method: `{goal, format, baseDir, items, excludes}` -> `{level, dict, solid, storeCompressed, reason}`
    pub fn auto_plan(&self, req: &QString) -> QString {
        use crate::core::automethod as am;
        let v: Value = serde_json::from_str(&req.to_string()).unwrap_or_default();
        let Some(goal) = v["goal"].as_str().and_then(am::Goal::parse) else { return q("{}") };
        let items: Vec<String> = v["items"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        let excludes = util::split_masks(v["excludes"].as_str().unwrap_or(""));
        let sc = am::scan(Path::new(v["baseDir"].as_str().unwrap_or("")), &items, &excludes);
        let plan = am::plan(&sc, goal, v["format"].as_str().unwrap_or("7z"), util::available_memory());
        q(serde_json::to_string(&plan).unwrap_or_default())
    }

    pub fn formats(&self) -> QString {
        q(serde_json::to_string(&ops::formats()).unwrap_or_default())
    }

    pub fn add_defaults(&self, names: &QString, external: &QString) -> QString {
        let names = names_of(names);
        let external = names_of(external);
        let s = &self.rust().st.settings;
        let fmt = s["defaultFormat"].as_str().unwrap_or("7z").to_string();
        let ext = ops::formats().into_iter().find(|f| f.id == fmt).map(|f| f.ext).unwrap_or(".7z");
        let level = s["defaultLevel"].as_u64().unwrap_or(3);
        // adding into the open archive
        if let Some(lv) = self.top() {
            if external.is_empty() {
                return q(json!({"intoArchive": true, "needFiles": true, "archive": lv.arc.path.to_string_lossy(), "prefix": lv.dir, "format": ops::format_id_for(&lv.arc.path).unwrap_or("7z"), "level": level, "password": lv.arc.password.clone().unwrap_or_default()}).to_string());
            }
            let base = Path::new(&external[0]).parent().map(|p| p.to_path_buf()).unwrap_or_default();
            let items: Vec<String> = external.iter().map(|p| Path::new(p).strip_prefix(&base).map(|r| r.to_string_lossy().to_string()).unwrap_or_else(|_| p.clone())).collect();
            return q(json!({"intoArchive": true, "archive": lv.arc.path.to_string_lossy(), "prefix": lv.dir, "baseDir": base.to_string_lossy(), "items": items, "format": ops::format_id_for(&lv.arc.path).unwrap_or("7z"), "level": level, "password": lv.arc.password.clone().unwrap_or_default()}).to_string());
        }
        let (base, items): (PathBuf, Vec<String>) = if !external.is_empty() {
            let base = Path::new(&external[0]).parent().map(|p| p.to_path_buf()).unwrap_or_default();
            let items = external.iter().map(|p| Path::new(p).strip_prefix(&base).map(|r| r.to_string_lossy().to_string()).unwrap_or_else(|_| p.clone())).collect();
            (base, items)
        } else {
            (self.rust().st.fs_dir.clone(), names)
        };
        let stem = if items.len() == 1 {
            let p = base.join(&items[0]);
            let n = util::file_name_of(&p);
            if p.is_dir() {
                n
            } else {
                match n.rfind('.') {
                    Some(i) if i > 0 => n[..i].to_string(),
                    _ => n,
                }
            }
        } else {
            let n = util::file_name_of(&base);
            if n.is_empty() || n == "/" { "Archive".into() } else { n }
        };
        q(json!({"intoArchive": false, "archive": base.join(format!("{stem}{ext}")).to_string_lossy(), "baseDir": base.to_string_lossy(), "items": items, "prefix": "", "format": fmt, "level": level, "password": ""}).to_string())
    }

    pub fn start_add(mut self: Pin<&mut Self>, spec: &QString) {
        let spec: AddSpec = match serde_json::from_str(&spec.to_string()) {
            Ok(s) => s,
            Err(e) => {
                self.as_mut().error(q(format!("Bad parameters: {e}")));
                return;
            }
        };
        let archive = PathBuf::from(&spec.archive);
        let current = self.top().map(|lv| (lv.arc.path.clone(), lv.arc.password.clone()));
        let name = util::file_name_of(&archive);
        self.spawn_job("add", format!("Creating archive {name}"), format!("Creating archive {name}"), move |ctx| {
            if let Err(e) = ops::add(ctx, &spec) {
                return fail(e);
            }
            match current {
                Some((p, pw)) if p == archive => Self::reload_outcome(ctx, &p, pw, String::new()),
                _ => {
                    // e.g. an edited file saved back after leaving the (nested) archive it came from
                    if let Err(e) = ops::write_back(ctx, &archive) {
                        return fail(e);
                    }
                    Outcome { ok: true, refresh: true, data: json!({"archive": archive.to_string_lossy()}).to_string(), ..Default::default() }
                }
            }
        });
    }

    pub fn extract_defaults(&self, names: &QString) -> QString {
        let names = names_of(names);
        let s = &self.rust().st.settings;
        let sub = s["extractToSubfolder"].as_bool().unwrap_or(true);
        let common = json!({
            "history": s["destHistory"], "openAfter": s["openAfterExtract"], "keepBroken": s["keepBroken"],
            "overwrite": s["overwrite"], "update": s["update"], "deleteArchive": s["deleteArchive"], "subfolders": sub
        });
        let (dest, multiple) = if let Some(lv) = self.top() {
            let real = if lv.arc.path.starts_with(util::temp_root()) { self.rust().st.fs_dir.join(lv.arc.name()) } else { lv.arc.path.clone() };
            let dir = real.parent().map(|p| p.to_path_buf()).unwrap_or_default();
            let d = if sub { dir.join(util::strip_archive_ext(&lv.arc.name())) } else { dir };
            (d, false)
        } else {
            let dir = self.rust().st.fs_dir.clone();
            if names.len() == 1 && sub {
                (dir.join(util::strip_archive_ext(&util::file_name_of(Path::new(&names[0])))), false)
            } else {
                (dir, names.len() > 1)
            }
        };
        let mut v = common;
        v["dest"] = json!(dest.to_string_lossy());
        v["multiple"] = json!(multiple);
        v["inArchive"] = json!(self.top().is_some());
        q(v.to_string())
    }

    pub fn start_extract(mut self: Pin<&mut Self>, names: &QString, opts: &QString) {
        let names = names_of(names);
        let raw: Value = serde_json::from_str(&opts.to_string()).unwrap_or(json!({}));
        let o: ExtractOpts = match serde_json::from_value::<ExtractOpts>(raw.clone()) {
            Ok(mut o) => {
                o.safety = self.rust().st.settings["safetyChecks"].as_bool().unwrap_or(true);
                o
            }
            Err(e) => {
                self.as_mut().error(q(format!("Bad parameters: {e}")));
                return;
            }
        };
        let smart = raw["smart"].as_bool().unwrap_or(false);
        // remember destination + choices
        if !smart {
            let st = self.as_mut().st();
            let mut hist: Vec<Value> = st.settings["destHistory"].as_array().cloned().unwrap_or_default();
            hist.retain(|h| h.as_str() != Some(o.dest.as_str()));
            hist.insert(0, json!(o.dest));
            hist.truncate(16);
            st.settings["destHistory"] = Value::Array(hist);
            if raw["save"].as_bool().unwrap_or(false) {
                for k in ["overwrite", "update", "keepBroken", "openAfter", "deleteArchive"] {
                    let key = if k == "openAfter" { "openAfterExtract" } else { k };
                    st.settings[key] = raw[k].clone();
                }
            }
            store_settings(&st.settings);
        }
        let subfolders = raw["subfolders"].as_bool().unwrap_or(false);
        let delete_archive = raw["deleteArchive"].as_u64().unwrap_or(0) == 2;
        let dest = o.dest.clone();
        if let Some(lv) = self.top() {
            let mut arc = lv.arc.clone();
            let mut o = o;
            let (base, sel) = if smart {
                // whole archive, next to the real archive file (nested archives: the current folder)
                let real = if arc.path.starts_with(util::temp_root()) { self.rust().st.fs_dir.join(arc.name()) } else { arc.path.clone() };
                o.dest = ops::smart_dest(&arc.index, &real).to_string_lossy().to_string();
                (String::new(), Vec::new())
            } else if raw["whole"].as_bool().unwrap_or(false) {
                // the whole archive, whichever of its folders is shown (the Wizard)
                (String::new(), Vec::new())
            } else {
                (lv.dir.clone(), names.iter().map(|n| self.arc_path_of(n)).collect())
            };
            let dest = o.dest.clone();
            let name = arc.name();
            self.spawn_job("extract", format!("Extracting from {name}"), format!("Extracting from {name}"), move |ctx| {
                let r = ops::extract(ctx, &mut arc, &sel, &base, &o);
                let data = json!({"dest": dest, "archives": [arc.path.to_string_lossy()]}).to_string();
                match r {
                    Ok(()) => Outcome { ok: true, data, password: arc.password, ..Default::default() },
                    Err(e) => Outcome { password: arc.password, ..fail(e) },
                }
            });
            return;
        }
        let archives: Vec<PathBuf> = names.iter().map(|n| self.resolve_fs(n)).filter(|p| p.is_file()).collect();
        if archives.is_empty() {
            self.as_mut().error(q("No archives selected."));
            return;
        }
        let title = if archives.len() == 1 { format!("Extracting from {}", util::file_name_of(&archives[0])) } else { format!("Extracting {} archives", archives.len()) };
        self.spawn_job("extract", title.clone(), title, move |ctx| {
            let mut failures = Vec::new();
            let mut dests: Vec<String> = Vec::new();
            for a in &archives {
                if ctx.cancelled() {
                    return fail(OpError::Cancelled);
                }
                let mut opts = o.clone();
                if subfolders {
                    opts.dest = Path::new(&o.dest).join(util::strip_archive_ext(&util::file_name_of(a))).to_string_lossy().to_string();
                }
                let r = ops::open(ctx, a).and_then(|mut arc| {
                    if smart {
                        opts.dest = ops::smart_dest(&arc.index, a).to_string_lossy().to_string();
                    }
                    dests.push(opts.dest.clone());
                    ops::extract(ctx, &mut arc, &[], "", &opts)
                });
                match r {
                    Ok(()) => {
                        if delete_archive && !ops::trash(a) {
                            ctx.msg(format!("Cannot delete {}", a.display()));
                        }
                    }
                    Err(OpError::Cancelled) => return fail(OpError::Cancelled),
                    Err(e) => failures.push(format!("{}: {e}", util::file_name_of(a))),
                }
            }
            let dest = if smart { dests.first().cloned().unwrap_or(dest) } else { dest };
            let data = json!({"dest": dest, "archives": archives.iter().map(|a| a.to_string_lossy().to_string()).collect::<Vec<_>>()}).to_string();
            if failures.is_empty() {
                Outcome { ok: true, refresh: true, data, ..Default::default() }
            } else {
                Outcome { ok: false, refresh: true, message: failures.join("\n"), data, ..Default::default() }
            }
        });
    }

    pub fn start_test(mut self: Pin<&mut Self>, names: &QString) {
        let names = names_of(names);
        if let Some(lv) = self.top() {
            let mut arc = lv.arc.clone();
            let name = arc.name();
            let sel: Vec<String> = names.iter().map(|n| self.arc_path_of(n)).collect();
            let what = if sel.is_empty() { "the tested archive" } else { "the tested files" };
            self.spawn_job("test", format!("Testing {name}"), format!("Testing {name}"), move |ctx| match ops::test(ctx, &mut arc, &sel) {
                Ok(true) => Outcome { ok: true, message: format!("No errors found in {what}."), password: arc.password, ..Default::default() },
                Ok(false) => Outcome { ok: false, message: format!("Errors were found in {what}."), password: arc.password, ..Default::default() },
                Err(e) => fail(e),
            });
            return;
        }
        let archives: Vec<PathBuf> = names.iter().map(|n| self.resolve_fs(n)).filter(|p| p.is_file()).collect();
        if archives.is_empty() {
            self.as_mut().error(q("Select one or more archives to test."));
            return;
        }
        self.spawn_job("test", "Testing archives".into(), "Testing archives".into(), move |ctx| {
            let mut bad = 0;
            for a in &archives {
                match ops::open(ctx, a).and_then(|mut arc| ops::test(ctx, &mut arc, &[])) {
                    Ok(true) => {}
                    Ok(false) => bad += 1,
                    Err(OpError::Cancelled) => return fail(OpError::Cancelled),
                    Err(e) => {
                        bad += 1;
                        ctx.msg(format!("{}: {e}", util::file_name_of(a)));
                    }
                }
            }
            if bad == 0 {
                Outcome { ok: true, message: format!("No errors found in {}.", plural(archives.len(), "tested archive", "tested archives")), ..Default::default() }
            } else {
                Outcome { ok: false, message: format!("Errors were found in {}.", plural(bad, "archive", "archives")), ..Default::default() }
            }
        });
    }

    pub fn start_delete(mut self: Pin<&mut Self>, names: &QString) {
        let names = names_of(names);
        if names.is_empty() || self.as_mut().refuse_tree_inner(&names) {
            return;
        }
        if let Some(lv) = self.top() {
            let mut arc = lv.arc.clone();
            let paths: Vec<String> = names.iter().map(|n| self.arc_path_of(n)).collect();
            let name = arc.name();
            self.spawn_job("delete", format!("Deleting from {name}"), format!("Deleting from {name}"), move |ctx| {
                if let Err(e) = ops::delete(ctx, &mut arc, &paths) {
                    return fail(e);
                }
                Self::reload_outcome(ctx, &arc.path.clone(), arc.password.clone(), String::new())
            });
            return;
        }
        let mut errors = Vec::new();
        for n in &names {
            let p = self.resolve_fs(n);
            if !ops::trash(&p) {
                errors.push(format!("Cannot move {} to the trash", p.display()));
            }
        }
        self.as_mut().rebuild();
        if !errors.is_empty() {
            self.as_mut().error(q(errors.join("\n")));
        }
    }

    pub fn start_rename(mut self: Pin<&mut Self>, old_name: &QString, new_name: &QString) {
        let (old, new) = (old_name.to_string(), new_name.to_string());
        if new.is_empty() || new.contains('/') || old == new || self.as_mut().refuse_tree_inner(std::slice::from_ref(&old)) {
            return;
        }
        if let Some(lv) = self.top() {
            let mut arc = lv.arc.clone();
            let from = self.arc_path_of(&old);
            let to = entry::join(entry::parent(&from), &new);
            self.spawn_job("rename", "Renaming".into(), format!("Renaming {old}"), move |ctx| {
                if let Err(e) = ops::rename(ctx, &mut arc, &from, &to) {
                    return fail(e);
                }
                Self::reload_outcome(ctx, &arc.path.clone(), arc.password.clone(), String::new())
            });
            return;
        }
        let from = self.resolve_fs(&old);
        let to = from.with_file_name(&new);
        if to.exists() {
            self.as_mut().error(q(format!("\"{new}\" already exists.")));
            return;
        }
        if let Err(e) = std::fs::rename(&from, &to) {
            self.as_mut().error(q(format!("Cannot rename: {e}")));
        }
        self.as_mut().rebuild();
        self.select(&[new]);
    }

    /// Moves `names` (rows of the open archive) into the folder row `target`, or one folder up for
    /// "..": a drag onto a folder inside the archive.
    pub fn start_move(self: Pin<&mut Self>, names: &QString, target: &QString) {
        let target = target.to_string();
        let Some(lv) = self.top() else { return };
        let mut arc = lv.arc.clone();
        let dest = if target == ".." { entry::parent(&lv.dir).to_string() } else { self.arc_path_of(&target) };
        let names = outermost(names_of(names));
        let froms: Vec<String> = names.iter().map(|n| self.arc_path_of(n)).collect();
        if froms.is_empty() {
            return;
        }
        let what = if names.len() == 1 { entry::base(&names[0]).to_string() } else { format!("{} items", names.len()) };
        let to = if dest.is_empty() { util::file_name_of(&arc.path) } else { entry::base(&dest).to_string() };
        self.spawn_job("move", "Moving".into(), format!("Moving {what} to {to}"), move |ctx| {
            if let Err(e) = ops::move_entries(ctx, &mut arc, &froms, &dest) {
                return fail(e);
            }
            Self::reload_outcome(ctx, &arc.path.clone(), arc.password.clone(), String::new())
        });
    }

    pub fn start_view(mut self: Pin<&mut Self>, name: &QString) {
        let name = name.to_string();
        if let Some(lv) = self.top() {
            let mut arc = lv.arc.clone();
            let path = self.arc_path_of(&name);
            if arc.index.is_dir(&path) {
                return;
            }
            self.spawn_job("view", "Extracting".into(), format!("Extracting {name}"), move |ctx| match ops::extract_temp(ctx, &mut arc, std::slice::from_ref(&path)) {
                Ok(dir) => Outcome { ok: true, data: json!({"path": dir.join(&path).to_string_lossy(), "name": entry::base(&path)}).to_string(), password: arc.password, ..Default::default() },
                Err(e) => fail(e),
            });
            return;
        }
        let p = self.resolve_fs(&name);
        if p.is_file() {
            let data = json!({"path": p.to_string_lossy(), "name": name}).to_string();
            self.as_mut().job_finished(q("view"), true, QString::default(), q(&data));
        }
    }

    pub fn start_open_external(mut self: Pin<&mut Self>, name: &QString) {
        let name = name.to_string();
        let Some(lv) = self.top() else {
            let p = self.resolve_fs(&name);
            let data = json!({"url": file_url(&p)}).to_string();
            self.as_mut().job_finished(q("external"), true, QString::default(), q(&data));
            return;
        };
        let mut arc = lv.arc.clone();
        let path = self.arc_path_of(&name);
        let prefix = entry::parent(&path).to_string();
        let modifiable = ops::writer_for(&arc.path) != ops::Tool::None && !arc.path.starts_with(util::temp_root());
        self.spawn_job("external", "Extracting".into(), format!("Extracting {name}"), move |ctx| match ops::extract_temp(ctx, &mut arc, std::slice::from_ref(&path)) {
            Ok(dir) => {
                let file = dir.join(&path);
                let temp = modifiable.then(|| TempWatch { file: file.clone(), archive: arc.path.clone(), prefix, password: arc.password.clone() });
                Outcome { ok: true, data: json!({"url": file_url(&file)}).to_string(), password: arc.password, temp, ..Default::default() }
            }
            Err(e) => fail(e),
        });
    }

    pub fn update_temp(mut self: Pin<&mut Self>, info: &QString) {
        let v: Value = serde_json::from_str(&info.to_string()).unwrap_or(json!({}));
        let Some(id) = v["id"].as_u64() else { return };
        let Some(tw) = self.rust().st.temps.get(id as usize) else { return };
        let spec = AddSpec {
            archive: tw.archive.to_string_lossy().to_string(),
            format: ops::format_id_for(&tw.archive).unwrap_or("7z").to_string(),
            level: 3,
            base_dir: tw.file.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
            items: vec![util::file_name_of(&tw.file)],
            prefix: tw.prefix.clone(),
            password: tw.password.clone().unwrap_or_default(),
            encrypt_names: false,
            ..Default::default()
        };
        // a temp file sits in <tmp>/<prefix>/<name>; stage from its own folder
        let spec_json = serde_json::to_string(&json!({
            "archive": spec.archive, "format": spec.format, "level": spec.level, "baseDir": spec.base_dir,
            "items": spec.items, "prefix": spec.prefix, "password": spec.password
        }))
        .unwrap_or_default();
        self.as_mut().start_add(&q(spec_json));
    }

    pub fn start_repair(mut self: Pin<&mut Self>, names: &QString) {
        let names = names_of(names);
        let path = match self.top() {
            Some(lv) => lv.arc.path.clone(),
            None => match names.first() {
                Some(n) => self.resolve_fs(n),
                None => {
                    self.as_mut().error(q("Select an archive to repair."));
                    return;
                }
            },
        };
        self.spawn_job("repair", "Repairing archive".into(), format!("Repairing {}", util::file_name_of(&path)), move |ctx| match ops::repair(ctx, &path) {
            Ok(text) => Outcome { ok: true, refresh: true, message: "Repair finished.".into(), data: json!([text]).to_string(), ..Default::default() },
            Err(e) => fail(e),
        });
    }

    pub fn start_info(mut self: Pin<&mut Self>, names: &QString) {
        let names = names_of(names);
        let arc_info = |a: &Opened, real: String| {
            let (dirs, files) = a.index.counts();
            let total = a.index.total_size();
            let packed = a.props.physical_size.unwrap_or_else(|| a.index.dir_totals("").1);
            let ratio = if total > 0 { (packed as f64 * 100.0 / total as f64).round() as i64 } else { 0 };
            json!({
                "kind": "archive", "name": a.name(), "location": real, "type": a.props.kind, "method": a.props.method,
                "folders": util::group(dirs as u64), "files": util::group(files as u64),
                "totalSize": format!("{} bytes", util::group(total)), "packedSize": format!("{} bytes", util::group(packed)),
                "ratio": ratio, "solid": a.props.solid, "multivolume": a.props.multivolume, "volumes": a.props.volumes,
                "headersEncrypted": a.props.headers_encrypted, "encryptedFiles": a.index.any_encrypted(),
                "locked": a.props.locked, "recovery": a.props.recovery, "comment": a.props.comment,
                "writable": ops::writer_for(&a.path) != ops::Tool::None,
                "parts": ops::volume_set(&a.path).len()
            })
        };
        if let Some(lv) = self.top() {
            let v = arc_info(&lv.arc, lv.display.clone());
            self.as_mut().job_finished(q("info"), true, QString::default(), q(v.to_string()));
            return;
        }
        let paths: Vec<PathBuf> = if names.is_empty() { vec![self.rust().st.fs_dir.clone()] } else { names.iter().map(|n| self.resolve_fs(n)).collect() };
        if paths.len() == 1 && paths[0].is_file() && util::looks_like_archive(&util::file_name_of(&paths[0])) {
            let p = paths[0].clone();
            self.spawn_job("info", "Reading archive".into(), format!("Reading {}", util::file_name_of(&p)), move |ctx| match ops::open(ctx, &p) {
                Ok(a) => Outcome { ok: true, data: arc_info(&a, p.to_string_lossy().to_string()).to_string(), ..Default::default() },
                Err(e) => fail(e),
            });
            return;
        }
        let (mut d, mut f, mut b, mut budget) = (0usize, 0usize, 0u64, 200_000usize);
        for p in &paths {
            match std::fs::symlink_metadata(p) {
                Ok(m) if m.is_dir() => {
                    d += 1;
                    dir_stats(p, &mut d, &mut f, &mut b, &mut budget);
                }
                Ok(m) => {
                    f += 1;
                    b += m.len();
                }
                Err(_) => {}
            }
        }
        let name = if paths.len() == 1 { util::file_name_of(&paths[0]) } else { format!("{} items", paths.len()) };
        let v = json!({"kind": "files", "name": name, "location": self.rust().st.fs_dir.to_string_lossy(), "folders": util::group(d as u64), "files": util::group(f as u64), "totalSize": format!("{} ({})", util::human(b), plural(b as usize, "byte", "bytes")), "partial": budget == 0});
        self.as_mut().job_finished(q("info"), true, QString::default(), q(v.to_string()));
    }

    pub fn start_find(mut self: Pin<&mut Self>, params: &QString) {
        let p: Value = serde_json::from_str(&params.to_string()).unwrap_or(json!({}));
        let masks = {
            let m = util::split_masks(p["mask"].as_str().unwrap_or("*"));
            if m.is_empty() { vec!["*".to_string()] } else { m }
        };
        let text = p["text"].as_str().unwrap_or("").to_string();
        let match_case = p["matchCase"].as_bool().unwrap_or(false);
        let recurse = p["subfolders"].as_bool().unwrap_or(true);
        let in_archives = p["inArchives"].as_bool().unwrap_or(false);
        let matcher = match search::Matcher::new(&text, p["regex"].as_bool().unwrap_or(false), match_case) {
            Ok(m) => m,
            Err(e) => {
                self.as_mut().error(q(e));
                self.as_mut().job_finished(q("find"), false, q("cancelled"), q("[]"));
                return;
            }
        };
        let arc_hit = |display: &str, archive: &str, h: &str| json!({"name": entry::base(h), "location": format!("{display}/{}", entry::parent(h)).trim_end_matches('/'), "archive": archive, "inner": h});
        if let Some(lv) = self.top() {
            let display = lv.display.clone();
            let hits = ops::find_in_index(&lv.arc.index, &lv.dir, &masks, recurse);
            if !matcher.is_active() {
                let res: Vec<Value> = hits.iter().map(|h| arc_hit(&display, &display, h)).collect();
                self.as_mut().job_finished(q("find"), true, QString::default(), q(Value::Array(res).to_string()));
                return;
            }
            let mut arc = lv.arc.clone();
            self.spawn_job("find", "Find files".into(), format!("Searching inside {}", arc.name()), move |ctx| {
                let files: Vec<String> = hits.into_iter().filter(|h| !arc.index.is_dir(h)).collect();
                match search::grep_archive(ctx, &mut arc, &files, &matcher) {
                    Ok(found) => Outcome { ok: true, data: Value::Array(found.iter().map(|h| arc_hit(&display, &display, h)).collect()).to_string(), password: arc.password, ..Default::default() },
                    Err(e) => fail(e),
                }
            });
            return;
        }
        let root = self.rust().st.fs_dir.clone();
        let hidden = *self.show_hidden();
        self.spawn_job("find", "Find files".into(), format!("Searching in {}", root.display()), move |ctx| {
            let mut res = Vec::new();
            let mut stack = vec![root.clone()];
            while let Some(dir) = stack.pop() {
                if ctx.checkpoint().is_err() || res.len() >= 5000 {
                    break;
                }
                ctx.progress(0, &dir.to_string_lossy());
                let Ok(rd) = std::fs::read_dir(&dir) else { continue };
                for de in rd.flatten() {
                    let name = de.file_name().to_string_lossy().to_string();
                    if !hidden && name.starts_with('.') {
                        continue;
                    }
                    let path = de.path();
                    let Ok(md) = std::fs::symlink_metadata(&path) else { continue };
                    if md.is_dir() {
                        if recurse {
                            stack.push(path.clone());
                        }
                        if !matcher.is_active() && util::any_wildcard(&masks, &name) {
                            res.push(json!({"name": name, "location": dir.to_string_lossy(), "path": path.to_string_lossy()}));
                        }
                        continue;
                    }
                    if in_archives && util::looks_like_archive(&name) {
                        // open silently (encrypted-header archives are skipped), search with the job's ctx
                        if let Ok(mut a) = ops::open(&Ctx::silent(Choice::No), &path) {
                            let names = ops::find_in_index(&a.index, "", &masks, true);
                            let ap = path.to_string_lossy().to_string();
                            let hits = if matcher.is_active() {
                                let files: Vec<String> = names.into_iter().filter(|h| !a.index.is_dir(h)).collect();
                                search::grep_archive(ctx, &mut a, &files, &matcher).unwrap_or_default()
                            } else {
                                names
                            };
                            res.extend(hits.iter().map(|h| arc_hit(&ap, &ap, h)));
                        }
                    }
                    if !util::any_wildcard(&masks, &name) || (matcher.is_active() && !search::grep_file(&path, &matcher)) {
                        continue;
                    }
                    res.push(json!({"name": name, "location": dir.to_string_lossy(), "path": path.to_string_lossy()}));
                }
            }
            if ctx.cancelled() {
                return fail(OpError::Cancelled);
            }
            Outcome { ok: true, data: Value::Array(res).to_string(), ..Default::default() }
        });
    }

    pub fn reveal(mut self: Pin<&mut Self>, result: &QString) {
        let v: Value = serde_json::from_str(&result.to_string()).unwrap_or(json!({}));
        if let (Some(archive), Some(inner)) = (v["archive"].as_str(), v["inner"].as_str()) {
            if self.top().map(|lv| lv.display == archive).unwrap_or(false) {
                self.as_mut().st().stack.last_mut().unwrap().dir = entry::parent(inner).to_string();
                self.as_mut().rebuild();
                self.select(&[entry::base(inner).to_string()]);
            } else {
                let p = PathBuf::from(archive);
                self.open_archive(p, archive.to_string(), entry::parent(inner).to_string(), false, vec![entry::base(inner).to_string()]);
            }
            return;
        }
        if let Some(p) = v["path"].as_str() {
            let p = PathBuf::from(p);
            if let Some(parent) = p.parent() {
                self.set_fs_dir(parent.to_path_buf(), vec![util::file_name_of(&p)]);
            }
        }
    }

    /// MIME data for dragging the given rows out of the window. Plain folders: file URLs. Inside an
    /// archive nothing is extracted yet (that froze the window on big archives): the drag carries
    /// Ark's DnD-extract marker, and the drop target tells us where to extract over D-Bus.
    pub fn drag_data(self: Pin<&mut Self>, names: &QString) -> QString {
        let names = names_of(names);
        if let Some(lv) = self.top() {
            let service = host::dnd_register(dnd_dropped);
            if service.is_empty() {
                return q("{}");
            }
            let sel: Vec<String> = names.iter().map(|n| self.arc_path_of(n)).collect();
            *DND.lock().unwrap() = Some(DndPending { thread: self.qt_thread(), arc: lv.arc.clone(), sel, base: lv.dir.clone() });
            return q(json!({
                "application/x-kde-ark-dndextract-service": service,
                "application/x-kde-ark-dndextract-path": "/DndExtract",
            })
            .to_string());
        }
        let inner: Vec<(PathBuf, String)> = names.iter().filter_map(|n| self.tree_inner(n)).collect();
        if !inner.is_empty() {
            // entries of an archive opened in the folder tree: extract on drop, like inside it
            let ap = inner[0].0.clone();
            let Some(arc) = self.rust().st.tree_arcs.get(&ap).cloned() else { return q("{}") };
            if inner.len() != names.len() || inner.iter().any(|(p, _)| *p != ap) {
                return q("{}");
            }
            let service = host::dnd_register(dnd_dropped);
            if service.is_empty() {
                return q("{}");
            }
            let parents: std::collections::HashSet<&str> = inner.iter().map(|(_, i)| entry::parent(i)).collect();
            let base = if parents.len() == 1 { parents.into_iter().next().unwrap_or("").to_string() } else { String::new() };
            let sel = inner.into_iter().map(|(_, i)| i).collect();
            *DND.lock().unwrap() = Some(DndPending { thread: self.qt_thread(), arc, sel, base });
            return q(json!({
                "application/x-kde-ark-dndextract-service": service,
                "application/x-kde-ark-dndextract-path": "/DndExtract",
            })
            .to_string());
        }
        let urls: Vec<String> = names.iter().map(|n| file_url(&self.resolve_fs(n))).collect();
        q(json!({"text/uri-list": urls.join("\r\n") + "\r\n"}).to_string())
    }

    /// Details view tree: opens or closes a folder in place (closing also closes everything in it).
    pub fn toggle_expand(mut self: Pin<&mut Self>, name: &QString) {
        let n = name.to_string();
        let st = self.as_mut().st();
        if st.expanded.contains(&n) {
            let inside = format!("{n}/");
            st.expanded.retain(|e| e != &n && !e.starts_with(&inside));
        } else {
            st.expanded.insert(n.clone());
            // an archive on disk: read its listing in the background, then show it
            if self.top().is_none() {
                if let Some((ap, inner)) = tree_archive(&self.rust().st.fs_dir, &n) {
                    if inner.is_empty() && !self.rust().st.tree_arcs.contains_key(&ap) {
                        let name = util::file_name_of(&ap);
                        self.as_mut().spawn_job("peek", "Reading archive".into(), format!("Reading {name}"), move |ctx| match ops::open(ctx, &ops::first_volume(&ap)) {
                            Ok(a) => Outcome { ok: true, peek: Some((ap, a)), ..Default::default() },
                            Err(e) => Outcome { untree: Some(n), ..fail(e) },
                        });
                    }
                }
            }
        }
        self.rebuild();
    }

    /// For a folder-tree row inside an archive on disk: (archive path, path inside it).
    fn tree_inner(&self, name: &str) -> Option<(PathBuf, String)> {
        if self.top().is_some() || !self.row(name).map(|r| r.inner).unwrap_or(false) {
            return None;
        }
        tree_archive(&self.rust().st.fs_dir, name).filter(|(_, inner)| !inner.is_empty())
    }

    /// Changing files inside an archive needs it opened; says so and returns true for such rows.
    fn refuse_tree_inner(mut self: Pin<&mut Self>, names: &[String]) -> bool {
        if names.iter().any(|n| self.tree_inner(n).is_some()) {
            self.as_mut().error(q("Open the archive to work with the files inside it (double-click them)."));
            return true;
        }
        false
    }

    pub fn collapse_all(mut self: Pin<&mut Self>) {
        if !self.rust().st.expanded.is_empty() {
            self.as_mut().st().expanded.clear();
            self.rebuild();
        }
    }

    /// Self-test: drops the drag that `drag_data` prepared on `dir`, through a real D-Bus call to
    /// ourselves, the same call Dolphin makes.
    pub fn dnd_self_test(self: Pin<&mut Self>, dir: &QString) -> bool {
        host::dnd_call_self(&dir.to_string())
    }

    /// Extracts the dragged archive entries into `dir` as a normal background job.
    fn dnd_extract(mut self: Pin<&mut Self>, dir: String, p: DndPending) {
        let dir = dir.strip_prefix("file://").map(str::to_string).unwrap_or(dir);
        if !Path::new(&dir).is_absolute() || !Path::new(&dir).is_dir() {
            self.as_mut().error(q(format!("Cannot extract to {dir}: only local folders are supported.")));
            return;
        }
        let s = &self.rust().st.settings;
        let o = ExtractOpts {
            dest: dir.clone(),
            update: s["update"].as_u64().unwrap_or(0) as u8,
            overwrite: s["overwrite"].as_u64().unwrap_or(0) as u8,
            paths: 0,
            keep_broken: s["keepBroken"].as_bool().unwrap_or(false),
            safety: s["safetyChecks"].as_bool().unwrap_or(true),
        };
        let DndPending { mut arc, sel, base, .. } = p;
        let name = arc.name();
        self.spawn_job("extract", format!("Extracting from {name}"), format!("Extracting from {name}"), move |ctx| {
            let r = ops::extract(ctx, &mut arc, &sel, &base, &o);
            let data = json!({"dest": dir, "archives": [arc.path.to_string_lossy()], "dnd": true}).to_string();
            match r {
                Ok(()) => Outcome { ok: true, data, password: arc.password, ..Default::default() },
                Err(e) => Outcome { password: arc.password, ..fail(e) },
            }
        });
    }

    /// File URLs for the clipboard; entries inside an archive are extracted to a temp folder first.
    fn clipboard_files(self: Pin<&mut Self>, names: &QString) -> Vec<PathBuf> {
        let names = names_of(names);
        if let Some(lv) = self.top() {
            let mut arc = lv.arc.clone();
            let paths: Vec<String> = names.iter().map(|n| self.arc_path_of(n)).collect();
            let ctx = Ctx::silent(Choice::Yes);
            let Ok(dir) = ops::extract_temp(&ctx, &mut arc, &paths) else { return Vec::new() };
            return paths.iter().map(|p| dir.join(p)).collect();
        }
        names.iter().map(|n| self.resolve_fs(n)).collect()
    }

    pub fn read_view(&self, path: &QString, mode: &QString) -> QString {
        q(view_json(Path::new(&path.to_string()), &mode.to_string(), 4 * 1024 * 1024).to_string())
    }

    /// CRC32 / SHA-256 / BLAKE3 for the selection (files in folders are expanded). Inside an archive
    /// the entries are extracted to a temp folder first. Result: job "checksums" with {base, rows}.
    pub fn start_checksums(mut self: Pin<&mut Self>, names: &QString) {
        let names = names_of(names);
        if names.is_empty() {
            self.as_mut().error(q("Select the files to calculate checksums for."));
            return;
        }
        if let Some(lv) = self.top() {
            let mut arc = lv.arc.clone();
            let dir = lv.dir.clone();
            let sel: Vec<String> = names.iter().map(|n| self.arc_path_of(n)).collect();
            let base = lv.arc.path.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
            self.spawn_job("checksums", "Calculating checksums".into(), format!("Checksums in {}", arc.name()), move |ctx| {
                let tmp = match ops::extract_temp(ctx, &mut arc, &sel) {
                    Ok(t) => t,
                    Err(e) => return fail(e),
                };
                let root = if dir.is_empty() { tmp.clone() } else { tmp.join(&dir) };
                let rel: Vec<String> = sel.iter().map(|p| if dir.is_empty() { p.clone() } else { p[dir.len() + 1..].to_string() }).collect();
                let r = hashing::hash_tree(ctx, &root, &rel);
                let _ = std::fs::remove_dir_all(&tmp);
                match r {
                    Ok(rows) => Outcome { ok: true, data: json!({"base": base, "rows": rows}).to_string(), password: arc.password, ..Default::default() },
                    Err(e) => fail(e),
                }
            });
            return;
        }
        let base = self.rust().st.fs_dir.clone();
        self.spawn_job("checksums", "Calculating checksums".into(), "Calculating checksums".into(), move |ctx| match hashing::hash_tree(ctx, &base, &names) {
            Ok(rows) => Outcome { ok: true, data: json!({"base": base.to_string_lossy(), "rows": rows}).to_string(), ..Default::default() },
            Err(e) => fail(e),
        });
    }

    /// Compares the open archive (current folder), or the selected archive, with `other`: a folder
    /// or another archive. Result: job "compare" with {left, right, rows}.
    pub fn start_compare(mut self: Pin<&mut Self>, names: &QString, other: &QString) {
        let names = names_of(names);
        let other = expand(&other.to_string());
        let left_arc: Option<(Opened, String)> = self.top().map(|lv| (lv.arc.clone(), lv.dir.clone()));
        let left_path = if left_arc.is_none() {
            match names.first() {
                Some(n) if names.len() == 1 && util::openable_inside(n) => Some(self.resolve_fs(n)),
                _ => {
                    self.as_mut().error(q("Open an archive, or select one archive, to compare it."));
                    return;
                }
            }
        } else {
            None
        };
        self.spawn_job("compare", "Comparing".into(), format!("Comparing with {}", util::file_name_of(&other)), move |ctx| {
            let left = match (left_arc, left_path) {
                (Some((a, dir)), _) => Side::Archive(Box::new(a), dir),
                (None, Some(p)) => match ops::open(ctx, &p) {
                    Ok(a) => Side::Archive(Box::new(a), String::new()),
                    Err(e) => return fail(e),
                },
                _ => return fail(OpError::Cancelled),
            };
            let right = if other.is_dir() {
                Side::Folder(other.clone())
            } else {
                match ops::open(ctx, &other) {
                    Ok(a) => Side::Archive(Box::new(a), String::new()),
                    Err(e) => return fail(e),
                }
            };
            match compare::compare(ctx, &left, &right) {
                Ok(rows) => Outcome { ok: true, data: json!({"left": left.label(), "right": right.label(), "rows": rows}).to_string(), ..Default::default() },
                Err(e) => fail(e),
            }
        });
    }

    /// Converts the selected archives (or the open one) to another format. Result: job "convert"
    /// with {created: [paths]}.
    pub fn start_convert(mut self: Pin<&mut Self>, names: &QString, spec: &QString) {
        let spec: ops::ConvertSpec = match serde_json::from_str(&spec.to_string()) {
            Ok(s) => s,
            Err(e) => {
                self.as_mut().error(q(format!("Bad parameters: {e}")));
                return;
            }
        };
        let sources: Vec<PathBuf> = match self.top() {
            Some(lv) if !lv.arc.path.starts_with(util::temp_root()) => vec![lv.arc.path.clone()],
            Some(_) => vec![],
            None => names_of(names).iter().filter(|n| util::openable_inside(n)).map(|n| self.resolve_fs(n)).collect(),
        };
        if sources.is_empty() {
            self.as_mut().error(q("Select one or more archives to convert."));
            return;
        }
        let title = if sources.len() == 1 { format!("Converting {}", util::file_name_of(&sources[0])) } else { format!("Converting {} archives", sources.len()) };
        self.spawn_job("convert", title.clone(), title, move |ctx| {
            let mut created = Vec::new();
            let mut failures = Vec::new();
            for src in &sources {
                match ops::convert(ctx, src, &spec) {
                    Ok(out) => created.push(out.to_string_lossy().to_string()),
                    Err(OpError::Cancelled) => return fail(OpError::Cancelled),
                    Err(e) => failures.push(format!("{}: {e}", util::file_name_of(src))),
                }
            }
            let data = json!({"created": created}).to_string();
            if failures.is_empty() {
                Outcome { ok: true, refresh: true, message: format!("Converted {}.", plural(created.len(), "archive", "archives")), data, ..Default::default() }
            } else {
                Outcome { ok: false, refresh: true, message: failures.join("\n"), data, ..Default::default() }
            }
        });
    }

    /// Creates PAR2 recovery files for the open archive or the selected file. Job "protect".
    pub fn start_protect(mut self: Pin<&mut Self>, names: &QString, redundancy: i32) {
        let target = match self.top() {
            Some(lv) if !lv.arc.path.starts_with(util::temp_root()) => Some(lv.arc.path.clone()),
            Some(_) => None,
            None => names_of(names).first().map(|n| self.resolve_fs(n)).filter(|p| p.is_file()),
        };
        let Some(path) = target else {
            self.as_mut().error(q("Select the archive to protect."));
            return;
        };
        let pct = redundancy.clamp(1, 100) as u32;
        let name = util::file_name_of(&path);
        self.spawn_job("protect", "Creating recovery files".into(), format!("Protecting {name}"), move |ctx| match ops::protect(ctx, &path, pct) {
            Ok(index) => Outcome {
                ok: true,
                refresh: true,
                message: format!("Created recovery files for {name} ({pct}% redundancy): {} and its recovery volume. Keep them next to the archive; Repair uses them automatically.", util::file_name_of(&index)),
                ..Default::default()
            },
            Err(e) => fail(e),
        });
    }

    /// True when the open archive is a real file whose format can store a comment Koffer can write.
    pub fn comment_supported(&self) -> bool {
        self.top().map(|lv| !lv.arc.path.starts_with(util::temp_root()) && ops::comment_supported(&lv.arc.path)).unwrap_or(false)
    }

    /// Sets the open archive's comment ("" clears it), then reloads the listing. Job "comment".
    pub fn start_set_comment(mut self: Pin<&mut Self>, text: &QString) {
        let Some(lv) = self.top() else { return };
        if !self.comment_supported() {
            self.as_mut().error(q("This archive format cannot store a comment. ZIP and RAR archives can."));
            return;
        }
        let (path, pw) = (lv.arc.path.clone(), lv.arc.password.clone());
        let text = text.to_string();
        self.spawn_job("comment", "Archive comment".into(), format!("Updating the comment of {}", util::file_name_of(&path)), move |ctx| {
            if let Err(e) = ops::set_comment(ctx, &path, &text) {
                return fail(e);
            }
            Self::reload_outcome(ctx, &path, pw, String::new())
        });
    }

    /// Joins the selected split archive (any part of name.001, name.002, ...) into one file. Job "join".
    pub fn start_join(mut self: Pin<&mut Self>, names: &QString) {
        let target = match self.top() {
            Some(lv) if !lv.arc.path.starts_with(util::temp_root()) => Some(lv.arc.path.clone()),
            Some(_) => None,
            None => names_of(names).first().map(|n| self.resolve_fs(n)),
        };
        let Some(path) = target else {
            self.as_mut().error(q("Select a part of a split archive (name.001, name.002, ...)."));
            return;
        };
        self.spawn_job("join", "Joining volumes".into(), format!("Joining {}", util::file_name_of(&ops::first_volume(&path))), move |ctx| match ops::join_volumes(ctx, &path) {
            Ok(out) => Outcome { ok: true, refresh: true, message: format!("Joined into {}.", util::file_name_of(&out)), data: json!({"created": [out.to_string_lossy()]}).to_string(), ..Default::default() },
            Err(e) => fail(e),
        });
    }

    /// Verifies a sha256sum/b3sum manifest. Result: job "verify" with [{name, status}].
    pub fn start_verify(self: Pin<&mut Self>, manifest: &QString) {
        let p = expand(&manifest.to_string());
        let name = util::file_name_of(&p);
        self.spawn_job("verify", "Verifying checksums".into(), format!("Verifying {name}"), move |ctx| match hashing::verify(ctx, &p) {
            Ok(rows) => {
                let bad = rows.iter().filter(|c| c.status != "ok").count();
                let message = if bad == 0 { format!("All {} files match.", rows.len()) } else { format!("{bad} of {} files do not match or are missing.", rows.len()) };
                Outcome { ok: bad == 0, message, data: json!(rows).to_string(), ..Default::default() }
            }
            Err(e) => fail(e),
        });
    }

    /// Writes rows from a checksums result as a sha256sum ("sha256") or b3sum ("blake3") manifest.
    pub fn save_manifest(mut self: Pin<&mut Self>, rows: &QString, path: &QString, algo: &QString) -> bool {
        let rows: Vec<hashing::Sums> = serde_json::from_str(&rows.to_string()).unwrap_or_default();
        let algo = if algo.to_string() == "blake3" { hashing::Algo::Blake3 } else { hashing::Algo::Sha256 };
        let text = hashing::manifest(&rows, algo);
        let p = expand(&path.to_string());
        match std::fs::write(&p, text) {
            Ok(()) => {
                if self.top().is_none() {
                    self.as_mut().rebuild();
                }
                true
            }
            Err(e) => {
                self.as_mut().error(q(format!("Cannot write {}: {e}", p.display())));
                false
            }
        }
    }

    /// Preview of the named row for the preview pane, answered through `previewReady`.
    /// Archive entries are extracted silently in a background thread; stale requests are dropped.
    pub fn request_preview(mut self: Pin<&mut Self>, name: &QString) {
        let name = name.to_string();
        let gen = self.rust().st.preview_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let cancel = std::mem::take(&mut self.as_mut().st().preview_cancel);
        cancel.store(true, Ordering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));
        self.as_mut().st().preview_cancel = cancel.clone();
        let Some(row) = self.row(&name).cloned() else {
            self.as_mut().preview_ready(q("{}"));
            return;
        };
        let mut base = json!({"name": name, "kind": "info", "icon": row.i, "type": row.t, "size": row.s, "modified": row.m, "isDir": row.d});
        if row.d {
            self.as_mut().preview_ready(q(base.to_string()));
            return;
        }
        let Some(lv) = self.top() else {
            merge_json(&mut base, preview_of(Path::new(&row.path)));
            self.as_mut().preview_ready(q(base.to_string()));
            return;
        };
        let Some(entry) = lv.arc.index.get(&row.path).cloned() else { return };
        if entry.size > 32 * 1024 * 1024 {
            base["note"] = json!("Too large to preview");
            self.as_mut().preview_ready(q(base.to_string()));
            return;
        }
        if entry.encrypted && lv.arc.password.is_none() {
            base["note"] = json!("Encrypted: open it once with the password to preview");
            self.as_mut().preview_ready(q(base.to_string()));
            return;
        }
        // a one-entry index keeps this cheap even for huge archives
        let mut mini = Opened { path: lv.arc.path.clone(), index: Index::new(vec![entry]), props: Default::default(), password: lv.arc.password.clone() };
        let gen_now = self.rust().st.preview_gen.clone();
        let thread = self.qt_thread();
        let inner = row.path.clone();
        // images are shown whole, text needs only its start
        let limit = if image_mime(&inner).is_some() { mini.index.get(&inner).map_or(0, |e| e.size) } else { PREVIEW_TEXT };
        std::thread::spawn(move || {
            let mut ctx = Ctx::silent(Choice::No);
            ctx.cancel = cancel;
            let mut got = None;
            let r = ops::read_entries(&ctx, &mut mini, std::slice::from_ref(&inner), limit, &mut |_, data, size| got = Some((data, size)));
            match (r, got) {
                (Ok(_), Some((data, size))) => merge_json(&mut base, preview_of_bytes(&inner, &data, size)),
                _ => base["note"] = json!("Preview not available"),
            }
            if gen_now.load(Ordering::SeqCst) == gen {
                let info = base.to_string();
                let _ = thread.queue(move |mut b: Pin<&mut qobject::Backend>| b.as_mut().preview_ready(q(info)));
            }
        });
    }

    /// Finds or makes thumbnails for the rows `names` in the background (newest request wins) and
    /// sends them in groups with `thumbnails_ready`.
    pub fn request_thumbnails(self: Pin<&mut Self>, names: &QString) {
        let gen = self.rust().st.thumb_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let names = names_of(names);
        let source = if let Some(lv) = self.top() {
            let files = names
                .iter()
                .take(5000)
                .filter_map(|n| {
                    let p = self.arc_path_of(n);
                    let e = lv.arc.index.get(&p).filter(|e| !e.is_dir)?;
                    Some((n.clone(), p, e.size, e.encrypted))
                })
                .collect();
            let mut arc = lv.arc.clone();
            arc.props = Default::default();
            thumbs::Source::Archive(Box::new(arc), files)
        } else {
            thumbs::Source::Disk(names.iter().take(5000).map(|n| (n.clone(), self.resolve_fs(n))).filter(|(_, p)| p.is_file()).collect())
        };
        let gen_now = self.rust().st.thumb_gen.clone();
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let stale = || gen_now.load(Ordering::SeqCst) != gen;
            thumbs::run(source, &stale, &mut |items| {
                if stale() {
                    return;
                }
                let map: serde_json::Map<String, Value> = items.into_iter().map(|(n, u)| (n, Value::String(u))).collect();
                let info = Value::Object(map).to_string();
                let _ = thread.queue(move |mut b: Pin<&mut qobject::Backend>| b.as_mut().thumbnails_ready(q(info)));
            });
        });
    }

    /// Works out in the background what extracting `names` with the Extract dialog's options would
    /// do at the destination, and answers with `extract_plan_ready` (an `ops::ExtractPlan`, or
    /// {"unavailable": reason}). Inside an archive it uses the listing already loaded; in a folder,
    /// it reads the listing of the one selected archive.
    pub fn plan_extract(self: Pin<&mut Self>, names: &QString, opts: &QString) {
        let gen = self.rust().st.plan_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let names = names_of(names);
        let raw: Value = serde_json::from_str(&opts.to_string()).unwrap_or(json!({}));
        let Ok(o) = serde_json::from_value::<ExtractOpts>(raw.clone()) else { return };
        let unavailable = |why: &str| json!({"unavailable": why}).to_string();
        let source = if let Some(lv) = self.top() {
            let sel: Vec<String> = names.iter().map(|n| self.arc_path_of(n)).collect();
            Ok((lv.arc.index.clone(), lv.dir.clone(), sel))
        } else {
            let archives: Vec<PathBuf> = names.iter().map(|n| self.resolve_fs(n)).filter(|p| p.is_file()).collect();
            match archives.as_slice() {
                [one] if !raw["subfolders"].as_bool().unwrap_or(false) => Err(Some(one.clone())),
                _ => Err(None),
            }
        };
        let gen_now = self.rust().st.plan_gen.clone();
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let info = match source {
                Ok((index, base, sel)) => serde_json::to_string(&ops::plan_extract(&index, &sel, &base, &o)).unwrap_or_default(),
                Err(Some(archive)) => match ops::open(&Ctx::silent(Choice::No), &archive) {
                    Ok(arc) => serde_json::to_string(&ops::plan_extract(&arc.index, &[], "", &o)).unwrap_or_default(),
                    Err(_) => unavailable("the archive's contents cannot be listed (a password may be needed)"),
                },
                Err(None) => unavailable("several archives"),
            };
            if gen_now.load(Ordering::SeqCst) == gen {
                let _ = thread.queue(move |mut b: Pin<&mut qobject::Backend>| b.as_mut().extract_plan_ready(q(info)));
            }
        });
    }

    pub fn answer_password(mut self: Pin<&mut Self>, password: &QString, ok: bool, remember: bool, archive: &QString) {
        let pw = ok.then(|| password.to_string());
        let rust = self.as_mut().rust_mut().get_mut();
        if let Some(j) = rust.asking_job() {
            // saved to KWallet only after the job succeeds with this password
            j.remember = match (&pw, remember) {
                (Some(p), true) => Some((archive.to_string(), p.clone())),
                _ => None,
            };
            let _ = j.tx.send(Answer::Password(pw));
        }
        rust.st.asking = None;
    }

    pub fn answer_confirm(mut self: Pin<&mut Self>, yes: bool) {
        let rust = self.as_mut().rust_mut().get_mut();
        if let Some(j) = rust.asking_job() {
            let _ = j.tx.send(Answer::Confirm(yes));
        }
        rust.st.asking = None;
    }

    pub fn answer_conflict(mut self: Pin<&mut Self>, choice: &QString, new_name: &QString) {
        let c = Choice::parse(&choice.to_string());
        let n = Some(new_name.to_string()).filter(|s| !s.is_empty());
        let rust = self.as_mut().rust_mut().get_mut();
        if let Some(j) = rust.asking_job() {
            let _ = j.tx.send(Answer::Conflict(c, n));
        }
        rust.st.asking = None;
    }

    fn publish_tabs(mut self: Pin<&mut Self>) {
        let st = &self.rust().st;
        let list: Vec<Value> = st
            .tabs
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let title = if i == st.active { tab_title(&st.fs_dir, &st.stack) } else { tab_title(&t.fs_dir, &t.stack) };
                json!({"id": t.id, "title": title, "active": i == st.active})
            })
            .collect();
        self.as_mut().set_tabs(q(Value::Array(list).to_string()));
    }

    /// Opens a new tab showing the current location.
    /// Records a change of location in the active tab's Back / Forward history.
    fn note_visit(mut self: Pin<&mut Self>) {
        {
            let st = self.as_mut().st();
            st.ensure_tab();
            let here = tab_location(&st.fs_dir, &st.stack);
            let tab = &mut st.tabs[st.active];
            if !here.is_empty() && here != tab.shown {
                let before = std::mem::replace(&mut tab.shown, here.clone());
                match tab.stepping.take() {
                    // arrived through Back / Forward: the place left goes on the other side
                    Some((target, going_back)) if target == here => {
                        if going_back { tab.forward.push(before) } else { tab.back.push(before) }
                    }
                    _ if !before.is_empty() => {
                        tab.back.push(before);
                        tab.forward.clear();
                    }
                    _ => {}
                }
            }
        }
        self.publish_history();
    }

    fn publish_history(mut self: Pin<&mut Self>) {
        let (back, forward) = {
            let st = &self.rust().st;
            st.tabs.get(st.active).map_or((false, false), |t| (!t.back.is_empty(), !t.forward.is_empty()))
        };
        self.as_mut().set_can_go_back(back);
        self.as_mut().set_can_go_forward(forward);
    }

    pub fn go_back(self: Pin<&mut Self>) {
        self.step_history(true);
    }

    pub fn go_forward(self: Pin<&mut Self>) {
        self.step_history(false);
    }

    fn step_history(mut self: Pin<&mut Self>, back: bool) {
        let target = {
            let st = self.as_mut().st();
            st.ensure_tab();
            let tab = &mut st.tabs[st.active];
            let Some(target) = (if back { tab.back.pop() } else { tab.forward.pop() }) else { return };
            tab.stepping = Some((target.clone(), back));
            target
        };
        self.as_mut().publish_history();
        self.as_mut().navigate(&q(target));
    }

    pub fn new_tab(mut self: Pin<&mut Self>) {
        {
            let st = self.as_mut().st();
            st.store_active();
            let current = &st.tabs[st.active];
            let copy = Tab { id: st.next_tab + 1, fs_dir: current.fs_dir.clone(), stack: current.stack.clone(), ..Default::default() };
            st.next_tab += 1;
            let at = st.active + 1;
            st.tabs.insert(at, copy);
            st.load_active(at);
        }
        self.as_mut().rebuild();
        self.select(&[]);
    }

    pub fn switch_tab(mut self: Pin<&mut Self>, index: i32) {
        let i = index.max(0) as usize;
        if i >= self.rust().st.tabs.len() || i == self.rust().st.active {
            return;
        }
        {
            let st = self.as_mut().st();
            st.store_active();
            st.load_active(i);
        }
        self.as_mut().rebuild();
        self.select(&[]);
    }

    /// Closes a tab (the last one stays). Jobs started there still finish; their results are dropped.
    pub fn close_tab(mut self: Pin<&mut Self>, index: i32) {
        let i = index.max(0) as usize;
        let n = self.rust().st.tabs.len();
        if n <= 1 || i >= n {
            return;
        }
        let was_active = i == self.rust().st.active;
        {
            let st = self.as_mut().st();
            st.store_active();
            st.tabs.remove(i);
            let next = if was_active { i.min(st.tabs.len() - 1) } else if st.active > i { st.active - 1 } else { st.active };
            st.load_active(next);
        }
        self.as_mut().rebuild();
        if was_active {
            self.select(&[]);
        }
    }

    /// Cancels the job shown in the progress window.
    pub fn cancel_job(self: Pin<&mut Self>) {
        if let Some(id) = self.focus_id() {
            self.cancel_job_id(id as i32);
        }
    }

    /// Cancels a running job, or removes a queued one.
    pub fn cancel_job_id(mut self: Pin<&mut Self>, id: i32) {
        let id = id as u64;
        let st = self.as_mut().st();
        if let Some(pos) = st.queue.iter().position(|p| p.id == id) {
            let p = st.queue.remove(pos).unwrap();
            self.as_mut().update_focus();
            self.as_mut().job_finished(q(&p.kind), false, q("cancelled"), q("[]"));
            return;
        }
        if let Some(j) = st.jobs.iter().find(|j| j.id == id) {
            j.cancel.store(true, Ordering::Relaxed);
            j.pause.store(false, Ordering::Relaxed);
            // unblock a worker waiting for an answer
            let _ = j.tx.send(Answer::Password(None));
        }
    }

    pub fn set_job_paused(mut self: Pin<&mut Self>, paused: bool) {
        let Some(id) = self.focus_id() else { return };
        if let Some(j) = self.as_mut().st().jobs.iter_mut().find(|j| j.id == id) {
            j.pause.store(paused, Ordering::Relaxed);
            j.paused = paused;
            if let Some(view) = &j.view {
                host::jobview_suspend(view, paused);
            }
        }
        self.as_mut().update_focus();
    }

    pub fn set_background(mut self: Pin<&mut Self>, background: bool) {
        let Some(id) = self.focus_id() else { return };
        if let Some(j) = self.as_mut().st().jobs.iter().find(|j| j.id == id) {
            j.background.store(background, Ordering::Relaxed);
        }
    }

    pub fn set_default_password(mut self: Pin<&mut Self>, password: &QString) {
        let pw = password.to_string();
        ops::set_default_password(Some(pw.clone()).filter(|p| !p.is_empty()));
        if let Some(lv) = self.as_mut().st().stack.last_mut() {
            if !pw.is_empty() {
                lv.arc.password = Some(pw);
            }
        }
        self.rebuild();
    }

    pub fn list_dirs(&self, path: &QString) -> QString {
        let p = expand(&path.to_string());
        let mut dir = p.clone();
        while !dir.is_dir() {
            if !dir.pop() {
                dir = PathBuf::from("/");
                break;
            }
        }
        let mut dirs: Vec<String> = std::fs::read_dir(&dir)
            .map(|rd| rd.flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| !n.starts_with('.')).collect())
            .unwrap_or_default();
        dirs.sort_by(|a, b| natural_cmp(&a.to_lowercase(), &b.to_lowercase()));
        q(json!({"path": dir.to_string_lossy(), "parent": dir.parent().map(|p| p.to_string_lossy().to_string()), "dirs": dirs, "home": std::env::var("HOME").unwrap_or_default()}).to_string())
    }

    pub fn make_dir(mut self: Pin<&mut Self>, parent: &QString, name: &QString) -> QString {
        let p = expand(&parent.to_string()).join(name.to_string());
        match std::fs::create_dir_all(&p) {
            Ok(()) => {
                if self.top().is_none() {
                    self.as_mut().rebuild();
                }
                q(p.to_string_lossy())
            }
            Err(e) => {
                self.as_mut().error(q(format!("Cannot create folder: {e}")));
                QString::default()
            }
        }
    }

    pub fn settings(&self) -> QString {
        q(self.rust().st.settings.to_string())
    }

    pub fn save_settings(mut self: Pin<&mut Self>, json: &QString) {
        if let Ok(v) = serde_json::from_str::<Value>(&json.to_string()) {
            if let Some(o) = v.as_object() {
                let st = self.as_mut().st();
                for (k, val) in o {
                    st.settings[k] = val.clone();
                }
                store_settings(&st.settings);
            }
        }
        ops::set_backup(self.rust().st.settings["backupArchives"].as_bool().unwrap_or(false));
        let (h, f, t) = {
            let s = &self.rust().st.settings;
            (s["showHidden"].as_bool().unwrap_or(false), s["flatView"].as_bool().unwrap_or(false), s["translucent"].as_bool().unwrap_or(false))
        };
        self.as_mut().set_show_hidden(h);
        self.as_mut().set_flat_view(f);
        self.as_mut().set_translucent(t);
        self.rebuild();
    }

    /// Blur behind the main window while the frosted setting is on (QML calls this when the
    /// window shows and when the setting changes).
    ///
    /// # Safety
    /// `window` is a live window handed over by QML (or null).
    pub unsafe fn apply_window_effects(&self, window: *mut qobject::QQuickWindow) {
        if !window.is_null() {
            // QQuickWindow derives from QWindow alone, so the pointers are the same
            qobject::enable_blur_behind(window.cast::<qobject::QWindow>(), self.translucent, &cxx_qt_lib::QRegion::default());
        }
    }

    pub fn match_mask(&self, mask: &QString) -> QString {
        let masks = util::split_masks(&mask.to_string());
        let names: Vec<&str> = self.rust().st.view.iter().filter(|r| !r.up && util::any_wildcard(&masks, &r.n)).map(|r| r.n.as_str()).collect();
        q(serde_json::to_string(&names).unwrap_or_default())
    }

    pub fn trash_paths(mut self: Pin<&mut Self>, paths: &QString) {
        for p in names_of(paths) {
            if !ops::trash(Path::new(&p)) {
                self.as_mut().error(q(format!("Cannot move {p} to the trash")));
            }
        }
        if self.top().is_none() {
            self.rebuild();
        }
    }

    /// Speed over time of the job the progress window shows, for its graph:
    /// {"points": [[seconds, bytes per second], ...], "now": seconds since it started}.
    pub fn job_speed_history(&self) -> QString {
        let st = &self.rust().st;
        let job = self.focus_id().and_then(|id| st.jobs.iter().find(|j| j.id == id));
        let (points, now) = job.map_or((vec![], 0.0), |j| (j.meter.history(), j.meter.elapsed().unwrap_or(0.0)));
        let points: Vec<[f32; 2]> = points.into_iter().map(|(t, v)| [t, v]).collect();
        q(json!({"points": points, "now": now}).to_string())
    }

    pub fn home_dir(&self) -> QString {
        q(std::env::var("HOME").unwrap_or_default())
    }

    pub fn url_paths(&self, urls: &QString) -> QString {
        let v: Vec<String> = names_of(urls).iter().map(|u| expand(u).to_string_lossy().to_string()).collect();
        q(serde_json::to_string(&v).unwrap_or_default())
    }

    pub fn current_archive(&self) -> QString {
        match self.top() {
            Some(lv) => q(json!({"path": lv.arc.path.to_string_lossy(), "name": util::file_name_of(Path::new(&lv.display))}).to_string()),
            None => q("{}"),
        }
    }

    pub fn wizard_extract_dest(&self, archive: &QString) -> QString {
        let path = expand(&archive.to_string());
        let stem = util::strip_archive_ext(&util::file_name_of(&path));
        let home = PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("Extracted");
        q(if stem.is_empty() { home } else { home.join(stem) }.to_string_lossy())
    }

    pub fn path_kind(&self, path: &QString) -> QString {
        let p = path.to_string();
        if p.trim().is_empty() {
            return QString::default();
        }
        match std::fs::metadata(expand(&p)) {
            Ok(m) if m.is_dir() => q("dir"),
            Ok(_) => q("file"),
            Err(_) => QString::default(),
        }
    }

    pub fn full_paths(&self, names: &QString) -> QString {
        let v: Vec<String> = names_of(names)
            .iter()
            .map(|n| match self.top() {
                Some(lv) => format!("{}/{}", lv.display, self.arc_path_of(n)),
                None => self.resolve_fs(n).to_string_lossy().to_string(),
            })
            .collect();
        q(v.join("\n"))
    }

    /// Puts the selection on the clipboard as files, for Dolphin and the desktop to paste (entries
    /// of an archive are extracted to a temporary folder first). Returns the paths, as a JSON list.
    pub fn copy_files(mut self: Pin<&mut Self>, names: &QString) -> QString {
        if self.as_mut().refuse_tree_inner(&names_of(names)) {
            return q("[]");
        }
        let files = self.as_mut().clipboard_files(names);
        if !files.is_empty() && !host::set_clipboard_files(&files) {
            self.as_mut().error(q("Cannot reach the clipboard"));
        }
        let v: Vec<String> = files.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        q(serde_json::to_string(&v).unwrap_or_default())
    }

    pub fn version(&self) -> QString {
        q(env!("CARGO_PKG_VERSION"))
    }

    /// The user guide (Markdown), built into the binary.
    pub fn user_guide(&self) -> QString {
        q(include_str!("../docs/user-guide.md"))
    }

    /// The archive change that Ctrl+Z would undo: {label, archive, time}, or {} when there is none.
    pub fn undo_info(&self) -> QString {
        match crate::core::undo::info() {
            Some(s) => q(json!({"label": s.label, "archive": s.archive, "time": util::fmt_time(Some(s.time))}).to_string()),
            None => q("{}"),
        }
    }

    /// Restores the archive as it was before the last change (job "undo").
    pub fn start_undo(self: Pin<&mut Self>) {
        let current = self.top().map(|lv| (lv.arc.path.clone(), lv.arc.password.clone()));
        // a change made inside a nested archive is undone in the real file further down the stack
        let outer: Vec<PathBuf> = self.rust().st.stack.iter().map(|lv| lv.arc.path.clone()).collect();
        let label = crate::core::undo::info().map(|s| s.label).unwrap_or_default();
        self.spawn_job("undo", "Undo".into(), format!("Undo: {label}"), move |ctx| match crate::core::undo::restore() {
            Ok(path) => {
                let message = format!("Undone: {label}");
                match current {
                    Some((p, pw)) if p == path => Self::reload_outcome(ctx, &p, pw, message),
                    _ if outer.contains(&path) => match ops::open(ctx, &path) {
                        Ok(a) => Outcome { ok: true, message, back_to: Some(a), ..Default::default() },
                        Err(e) => fail(e),
                    },
                    _ => Outcome { ok: true, refresh: true, message, ..Default::default() },
                }
            }
            Err(e) => fail(e),
        });
    }

    /// Recently opened archives that still exist, newest first.
    pub fn recent_archives(&self) -> QString {
        let list: Vec<Value> = self.rust().st.settings["recentArchives"].as_array().cloned().unwrap_or_default().into_iter().filter(|p| p.as_str().map(|s| Path::new(s).is_file()).unwrap_or(false)).collect();
        q(Value::Array(list).to_string())
    }

    pub fn clear_recent(mut self: Pin<&mut Self>) {
        let st = self.as_mut().st();
        st.settings["recentArchives"] = json!([]);
        store_settings(&st.settings);
    }

    /// Remembers every tab's location (only when "restore session" is on).
    pub fn save_session(mut self: Pin<&mut Self>) {
        if !self.rust().st.settings["restoreSession"].as_bool().unwrap_or(false) {
            return;
        }
        let st = self.as_mut().st();
        let list: Vec<Value> = st
            .tabs
            .iter()
            .enumerate()
            .map(|(i, t)| json!(if i == st.active { tab_location(&st.fs_dir, &st.stack) } else { tab_location(&t.fs_dir, &t.stack) }))
            .collect();
        st.settings["session"] = Value::Array(list);
        st.settings["sessionActive"] = json!(st.active);
        store_settings(&st.settings);
    }

    /// Narrows the current list to names matching `text` ("" shows everything).
    pub fn apply_filter(mut self: Pin<&mut Self>, text: &QString) {
        let loc = self.location().to_string();
        self.as_mut().st().filter_loc = loc;
        self.as_mut().set_filter(text.clone());
        self.rebuild();
    }

    pub fn log_path(&self) -> QString {
        let p = crate::core::log::path();
        if !p.exists() {
            let _ = crate::core::log::append_to(&p, "gui", "log", "Log created", true, "", &[]);
        }
        q(p.to_string_lossy())
    }

    pub fn wallet_ok(&self) -> bool {
        host::wallet_available()
    }

    pub fn can_open_inside(&self, name: &QString) -> bool {
        util::openable_inside(&name.to_string())
    }

    pub fn is_archive_name(&self, name: &QString) -> bool {
        util::looks_like_archive(&name.to_string())
    }

    /// Sends a desktop notification unless disabled in settings. `path` (optional) is shown as a link.
    pub fn send_notification(&self, summary: &QString, body: &QString, icon: &QString, path: &QString) -> bool {
        if !self.rust().st.settings["notifications"].as_bool().unwrap_or(true) {
            return false;
        }
        let p = path.to_string();
        let url = if p.is_empty() { String::new() } else { file_url(Path::new(&p)) };
        host::notify(&summary.to_string(), &body.to_string(), &icon.to_string(), &url)
    }
}

// ---------- list model ----------

const ROLES: [&str; 16] = ["name", "isDir", "isUp", "size", "packed", "kind", "modified", "crc", "method", "attrs", "iconName", "encrypted", "label", "depth", "hasChildren", "expanded"];
const ROLE_BASE: i32 = 0x0100; // Qt::UserRole

impl qobject::Backend {
    fn row_at(&self, row: i32) -> Option<&Row> {
        usize::try_from(row).ok().and_then(|r| self.rust().st.view.get(r))
    }

    pub fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let Some(r) = self.row_at(index.row()) else { return QVariant::default() };
        let s = |v: &str| QVariant::from(&q(v));
        match role - ROLE_BASE {
            0 => s(&r.n),
            1 => QVariant::from(&r.d),
            2 => QVariant::from(&r.up),
            3 => s(&r.s),
            4 => s(&r.p),
            5 => s(&r.t),
            6 => s(&r.m),
            7 => s(&r.c),
            8 => s(&r.x),
            9 => s(&r.a),
            10 => s(&r.i),
            11 => QVariant::from(&r.e),
            12 => s(if r.depth > 0 { r.n.rsplit('/').next().unwrap_or(&r.n) } else { &r.n }),
            13 => QVariant::from(&(r.depth as i32)),
            14 => QVariant::from(&r.kids),
            15 => QVariant::from(&r.open),
            _ => QVariant::default(),
        }
    }

    pub fn row_count(&self, _parent: &QModelIndex) -> i32 {
        self.rust().st.view.len() as i32
    }

    pub fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut h = QHash::<QHashPair_i32_QByteArray>::default();
        for (i, name) in ROLES.iter().enumerate() {
            h.insert(ROLE_BASE + i as i32, QByteArray::from(*name));
        }
        h
    }

    pub fn row_name(&self, row: i32) -> QString {
        self.row_at(row).map(|r| q(&r.n)).unwrap_or_default()
    }

    pub fn row_is_up(&self, row: i32) -> bool {
        self.row_at(row).map(|r| r.up).unwrap_or(false)
    }

    pub fn row_is_dir(&self, row: i32) -> bool {
        self.row_at(row).map(|r| r.d).unwrap_or(false)
    }

    /// Row of `name` in the current view, or -1.
    pub fn row_index(&self, name: &QString) -> i32 {
        self.rust().st.view_index.get(&name.to_string()).map(|&i| i as i32).unwrap_or(-1)
    }

    /// Names of all non-".." rows in view order (used for range/all/invert selection).
    pub fn row_names(&self) -> QString {
        let v: Vec<&str> = self.rust().st.view.iter().filter(|r| !r.up).map(|r| r.n.as_str()).collect();
        q(serde_json::to_string(&v).unwrap_or_default())
    }
}

/// Text / hex / image description of a file for the viewer and preview pane.
/// Reads at most `limit` bytes.
/// The MIME type of an image the preview can show, from the file name.
fn image_mime(name: &str) -> Option<&'static str> {
    let lower = name.to_lowercase();
    let ext = lower.rsplit_once('.')?.1;
    Some(match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        _ => return None,
    })
}

/// How much of a text file the preview pane shows.
const PREVIEW_TEXT: u64 = 64 * 1024;

fn view_json(path: &Path, mode: &str, limit: u64) -> Value {
    if (mode == "auto" || mode == "image") && image_mime(&path.to_string_lossy()).is_some() {
        return json!({"kind": "image", "url": file_url(path)});
    }
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let mut data = Vec::new();
    if let Ok(f) = std::fs::File::open(path) {
        use std::io::Read;
        let _ = f.take(limit).read_to_end(&mut data);
    }
    view_bytes(&data, size, mode)
}

/// Text or hex view of the first bytes of a file whose whole size is `size`.
fn view_bytes(data: &[u8], size: u64, mode: &str) -> Value {
    let head = &data[..data.len().min(8192)];
    let binary = head.contains(&0) || (std::str::from_utf8(head).is_err() && String::from_utf8_lossy(head).matches('\u{FFFD}').count() > 32);
    if mode == "hex" || (mode == "auto" && binary) {
        let mut s = String::new();
        for (i, chunk) in data.chunks(16).take(65536 / 16 * 4).enumerate() {
            s.push_str(&format!("{:08X}  ", i * 16));
            for j in 0..16 {
                match chunk.get(j) {
                    Some(b) => s.push_str(&format!("{b:02X} ")),
                    None => s.push_str("   "),
                }
                if j == 7 {
                    s.push(' ');
                }
            }
            s.push(' ');
            for &b in chunk {
                s.push(if (0x20..0x7f).contains(&b) { b as char } else { '.' });
            }
            s.push('\n');
        }
        return json!({"kind": "hex", "text": s, "size": util::group(size), "truncated": size > 262144});
    }
    json!({"kind": "text", "text": String::from_utf8_lossy(data), "size": util::group(size), "truncated": size > data.len() as u64})
}

/// Preview-pane flavour of `view_json`: small text excerpt, images by URL, binaries as info.
fn preview_of(path: &Path) -> Value {
    binary_as_info(view_json(path, "auto", PREVIEW_TEXT))
}

/// Preview of a file read into memory (from inside an archive): images as a data: URL, so
/// nothing is written to disk.
fn preview_of_bytes(name: &str, data: &[u8], size: u64) -> Value {
    if let Some(mime) = image_mime(name) {
        return json!({"kind": "image", "url": format!("data:{mime};base64,{}", util::base64(data))});
    }
    binary_as_info(view_bytes(data, size, "auto"))
}

fn binary_as_info(v: Value) -> Value {
    if v["kind"] == "hex" { json!({"kind": "info", "note": "Binary file"}) } else { v }
}

fn merge_json(base: &mut Value, extra: Value) {
    if let (Some(b), Value::Object(e)) = (base.as_object_mut(), extra) {
        for (k, v) in e {
            b.insert(k, v);
        }
    }
}

impl BackendRust {
    /// The job that asked the current question (falls back to the focused job).
    fn asking_job(&mut self) -> Option<&mut JobSlot> {
        let id = self.st.asking.or_else(|| self.st.jobs.iter().find(|j| j.heavy).or_else(|| self.st.jobs.first()).map(|j| j.id))?;
        self.st.jobs.iter_mut().find(|j| j.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::outermost;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn contents_of_a_selected_folder_are_not_listed_twice() {
        assert_eq!(outermost(v(&["docs", "docs/a.txt", "docs/sub/b.txt", "readme"])), v(&["docs", "readme"]));
        // order and position of the folder do not matter
        assert_eq!(outermost(v(&["docs/sub/b.txt", "x", "docs"])), v(&["x", "docs"]));
        // nested folders: only the outermost one stays
        assert_eq!(outermost(v(&["a/b", "a/b/c", "a/b/c/d"])), v(&["a/b"]));
    }

    #[test]
    fn similar_names_are_not_mistaken_for_contents() {
        assert_eq!(outermost(v(&["doc", "docs/a.txt", "doc.txt"])), v(&["doc", "docs/a.txt", "doc.txt"]));
        assert_eq!(outermost(v(&["a", "a", "b"])), v(&["a", "b"]));
    }
}
