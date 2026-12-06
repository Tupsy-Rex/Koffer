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
    // KWindowSystem: the frosted-window setting asks KWin to blur behind Koffer (KWindowEffects)
    let kws = pkg_config_includes("KF6WindowSystem").expect("KF6WindowSystem development files are needed (pkg-config KF6WindowSystem)");
    println!("cargo:rustc-link-lib=KF6WindowSystem");
    let builder = CxxQtBuilder::new_qml_module(QmlModule::new("org.koffer.app").qml_files(qml));
    // SAFETY: only adds include paths; nothing that conflicts with cxx-qt's own flags.
    let builder = unsafe {
        builder.cc_builder(move |cc| {
            for d in &kws {
                cc.include(d);
            }
        })
    };
    builder
        .qt_module("Widgets")
        .qt_module("Quick")
        .qt_module("QuickControls2")
        .files(["src/bridge.rs"])
        .build();
}

fn pkg_config_includes(lib: &str) -> Option<Vec<String>> {
    let out = std::process::Command::new("pkg-config").args(["--cflags-only-I", lib]).output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).split_whitespace().filter_map(|f| f.strip_prefix("-I").map(String::from)).collect())
}
