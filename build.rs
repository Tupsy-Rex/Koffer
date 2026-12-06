use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    let qml = [
        "qml/Main.qml",
        "qml/FileTable.qml",
        "qml/DialogWindow.qml",
        "qml/AddDialog.qml",
        "qml/PasswordSetDialog.qml",
        "qml/ExtractDialog.qml",
        "qml/ProgressWindow.qml",
        "qml/ReplaceDialog.qml",
        "qml/PasswordDialog.qml",
        "qml/InfoDialog.qml",
        "qml/FindDialog.qml",
        "qml/ViewerWindow.qml",
        "qml/WizardDialog.qml",
        "qml/SettingsDialog.qml",
        "qml/MessagesDialog.qml",
        "qml/FavoritesDialog.qml",
        "qml/TextPrompt.qml",
        "qml/ChecksumDialog.qml",
        "qml/CompareDialog.qml",
        "qml/ConvertDialog.qml",
        "qml/JobsWindow.qml",
        "qml/GuideWindow.qml",
        "qml/MnemonicLabel.qml",
    ];
    for f in qml {
        println!("cargo:rerun-if-changed={f}");
    }
    println!("cargo:rerun-if-changed=docs/user-guide.md");
    println!("cargo:rerun-if-changed=cpp/host.cpp");
    println!("cargo:rerun-if-changed=cpp/host.h");
    // Optional: KWindowSystem lets the frosted-window setting ask KWin to blur behind Koffer.
    let kws = std::process::Command::new("pkg-config")
        .args(["--cflags-only-I", "KF6WindowSystem"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().filter_map(|f| f.strip_prefix("-I").map(String::from)).collect::<Vec<_>>());
    let builder = CxxQtBuilder::new_qml_module(QmlModule::new("org.koffer.app").qml_files(qml));
    let builder = match kws {
        Some(dirs) => {
            println!("cargo:rustc-link-lib=KF6WindowSystem");
            // SAFETY: only adds include paths and a define; nothing that conflicts with cxx-qt's own flags.
            unsafe {
                builder.cc_builder(move |cc| {
                    for d in &dirs {
                        cc.include(d);
                    }
                    cc.define("KOFFER_HAVE_KWINDOWSYSTEM", None);
                })
            }
        }
        None => builder,
    };
    builder
        .qt_module("Widgets")
        .qt_module("Quick")
        .qt_module("QuickControls2")
        .qt_module("DBus")
        .files(["src/bridge.rs"])
        .cpp_file("cpp/host.cpp")
        .include_dir("cpp")
        .build();
}
