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
    ];
    for f in qml {
        println!("cargo:rerun-if-changed={f}");
    }
    println!("cargo:rerun-if-changed=cpp/host.cpp");
    println!("cargo:rerun-if-changed=cpp/host.h");
    CxxQtBuilder::new_qml_module(QmlModule::new("org.qrar.app").qml_files(qml))
        .qt_module("Widgets")
        .qt_module("Quick")
        .qt_module("QuickControls2")
        .qt_module("DBus")
        .files(["src/bridge.rs"])
        .cpp_file("cpp/host.cpp")
        .include_dir("cpp")
        .build();
}
