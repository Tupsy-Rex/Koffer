extern crate cxx_qt_lib;

mod bridge;
mod cli;
mod core;
mod host;
mod thumbs;

use serde_json::json;
use std::path::PathBuf;

const HELP: &str = "Koffer - archive manager for KDE Plasma

Usage:
  koffer [PATH]                      Open a folder or an archive
  koffer --add FILES...              Show the \"Archive name and parameters\" dialog
  koffer --add-to ARCHIVE FILES...   Add files to ARCHIVE with default settings
  koffer --extract ARCHIVES...       Show the \"Extraction path and options\" dialog
  koffer --extract-here ARCHIVES...  Extract next to the archive
  koffer --extract-subdir ARCHIVES...  Extract each archive to a folder named after it
  koffer --extract-smart ARCHIVES...   Extract here; several top-level items get their own folder
  koffer --help

";

fn absolute(p: &str) -> String {
    let p = p.strip_prefix("file://").unwrap_or(p);
    let pb = PathBuf::from(p);
    let abs = if pb.is_absolute() { pb } else { std::env::current_dir().unwrap_or_default().join(pb) };
    abs.to_string_lossy().to_string()
}

/// Starts the Qt application and the QML window; returns the process exit code.
fn run_gui(headless: bool) -> i32 {
    use cxx_qt_lib::{QByteArray, QMap, QQmlApplicationEngine, QQuickStyle, QString, QUrl, QVariant};
    let mut app = cxx_qt_lib_extras::QApplication::new();
    let Some(mut a) = app.as_mut() else { return 1 };
    a.as_mut().set_application_name(&QString::from("koffer"));
    a.as_mut().set_application_display_name(&QString::from("Koffer"));
    a.as_mut().set_organization_name(&QString::from("Koffer"));
    bridge::qobject::GuiApplication::set_desktop_file_name(&QString::from("org.koffer.Koffer"));
    // Launched from Dolphin the only window is the Add or Extract dialog: closing it must not quit
    // the app while the job it started is still running (Main.qml quits when the job is done).
    if headless {
        bridge::qobject::GuiApplication::set_quit_on_last_window_closed(false);
    }
    if std::env::var_os("QT_QUICK_CONTROLS_STYLE").is_none_or(|s| s.is_empty()) {
        QQuickStyle::set_style(&QString::from("org.kde.desktop"));
    }
    // lets the main window go translucent when the frosted setting is on
    bridge::qobject::QQuickWindow::set_default_alpha_buffer(true);
    let mut engine = QQmlApplicationEngine::new();
    let Some(mut e) = engine.as_mut() else { return 1 };
    e.as_mut().on_object_creation_failed(|_, _| std::process::exit(1)).release();
    // the translator first, so the window's texts come out translated
    e.as_mut().load_data(&QByteArray::from("import org.koffer.app\nTranslator {}\n"), &QUrl::from("qrc:/koffer/Translator.qml"));
    let mut props = QMap::default();
    props.insert(QString::from("headless"), QVariant::from(&headless));
    e.as_mut().set_initial_properties(&props);
    e.as_mut().load(&QUrl::from("qrc:/qt/qml/org/koffer/app/qml/Main.qml"));
    a.exec()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    for m in core::util::migrate_legacy() {
        eprintln!("koffer: moved {m} (QRAR is now called Koffer)");
    }
    // command line mode: no window, no Qt event loop
    if args.first().map(|a| cli::COMMANDS.contains(&a.as_str())).unwrap_or(false) {
        core::util::cleanup_stale();
        core::ops::set_trash_fn(host::move_to_trash);
        let code = cli::run(&args, &mut std::io::stdout());
        core::util::cleanup_temp();
        std::process::exit(code);
    }
    let mut req = json!({"mode": "browse"});
    if let Some(first) = args.first() {
        let files: Vec<String> = args.iter().skip(1).map(|a| absolute(a)).collect();
        match first.as_str() {
            "-V" | "--version" => {
                println!("koffer {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "-h" | "--help" => {
                print!("{HELP}{}", cli::HELP);
                return;
            }
            "--add" => req = json!({"mode": "add", "files": files}),
            "--add-to" => {
                let archive = files.first().cloned().unwrap_or_default();
                req = json!({"mode": "addto", "archive": archive, "files": files.iter().skip(1).collect::<Vec<_>>()});
            }
            "--extract" => req = json!({"mode": "extract", "files": files}),
            "--extract-here" => req = json!({"mode": "extracthere", "files": files}),
            "--extract-subdir" => req = json!({"mode": "extractsub", "files": files}),
            "--extract-smart" => req = json!({"mode": "extractsmart", "files": files}),
            "--bench" => req = json!({"mode": "bench", "path": files.first().cloned().unwrap_or_default()}),
            "--selftest" => req = json!({"mode": "selftest", "path": files.first().cloned().unwrap_or_default()}),
            // koffer --screenshots DEMO_DIR OUT_DIR: the README/AppStream screenshots, offscreen
            "--screenshots" => req = json!({"mode": "screenshots", "path": files.first().cloned().unwrap_or_default(), "out": files.get(1).cloned().unwrap_or_default()}),
            p => req = json!({"mode": "browse", "path": absolute(p)}),
        }
    }
    core::util::cleanup_stale();
    let headless = req["mode"] != "browse" && req["mode"] != "selftest" && req["mode"] != "bench" && req["mode"] != "screenshots";
    let _ = bridge::STARTUP.set(req);
    core::ops::set_trash_fn(host::move_to_trash);
    let code = run_gui(headless);
    core::util::cleanup_temp();
    std::process::exit(code);
}
