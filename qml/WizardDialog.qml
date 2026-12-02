import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Dialogs
import org.kde.kirigami as Kirigami

// Step-by-step helper for people new to archives.
DialogWindow {
    id: dlg
    property var backendRef
    property int step: 0
    property int choice: 0
    property string archive: ""
    signal extractArchive(string path)
    signal createArchive(var paths, string archive)

    title: qsTr("Wizard")
    width: 500
    height: 340

    function start() {
        step = 0
        archive = ""
        open()
    }

    RowLayout {
        spacing: 16
        Layout.fillWidth: true
        Layout.fillHeight: true
        Kirigami.Icon { source: "tools-wizard"; implicitWidth: 64; implicitHeight: 64; Layout.alignment: Qt.AlignTop }
        StackLayout {
            currentIndex: dlg.step
            Layout.fillWidth: true
            Layout.fillHeight: true
            ColumnLayout {
                Label { text: qsTr("What would you like to do?"); font.bold: true }
                ButtonGroup { id: g }
                RadioButton { text: qsTr("&Unpack an archive"); ButtonGroup.group: g; checked: dlg.choice === 0; onClicked: dlg.choice = 0 }
                RadioButton { text: qsTr("&Create a new archive"); ButtonGroup.group: g; checked: dlg.choice === 1; onClicked: dlg.choice = 1 }
                RadioButton { text: qsTr("&Add files to an existing archive"); ButtonGroup.group: g; checked: dlg.choice === 2; onClicked: dlg.choice = 2 }
                Item { Layout.fillHeight: true }
            }
            ColumnLayout {
                Label {
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    text: dlg.choice === 1 ? "Choose the files to put into the new archive. You can set the archive name and options in the next window."
                        : dlg.choice === 2 ? (dlg.archive ? "Archive: " + dlg.archive + "\n\nNow choose the files to add." : "Choose the archive to add files to.")
                        : "Choose the archive to unpack. You can set the destination folder in the next window."
                }
                Item { Layout.fillHeight: true }
            }
        }
    }

    buttons: [
        Button { text: qsTr("< &Back"); enabled: dlg.step > 0; onClicked: { dlg.step = 0; dlg.archive = "" } },
        Button {
            text: dlg.step === 0 ? "&Next >" : "&Choose..."
            highlighted: true
            onClicked: {
                if (dlg.step === 0) { dlg.step = 1; return }
                if (dlg.choice === 1 || (dlg.choice === 2 && dlg.archive)) filesPicker.open()
                else archivePicker.open()
            }
        },
        Button { text: qsTr("Cancel"); onClicked: dlg.close() }
    ]

    FileDialog {
        id: archivePicker
        title: qsTr("Select archive")
        nameFilters: ["Archives (*.7z *.zip *.rar *.tar *.gz *.tgz *.bz2 *.xz *.zst *.cab *.iso *.jar)", "All files (*)"]
        onAccepted: {
            var p = JSON.parse(dlg.backendRef.urlPaths(JSON.stringify([selectedFile.toString()])))[0]
            if (dlg.choice === 0) { dlg.accept(); dlg.extractArchive(p) }
            else dlg.archive = p
        }
    }
    FileDialog {
        id: filesPicker
        title: qsTr("Select files")
        fileMode: FileDialog.OpenFiles
        onAccepted: {
            var u = []
            for (var i = 0; i < selectedFiles.length; i++) u.push(selectedFiles[i].toString())
            var paths = JSON.parse(dlg.backendRef.urlPaths(JSON.stringify(u)))
            dlg.accept()
            dlg.createArchive(paths, dlg.choice === 2 ? dlg.archive : "")
        }
    }
}
