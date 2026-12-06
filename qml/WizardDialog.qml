import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Dialogs
import org.kde.kirigami as Kirigami

// Step-by-step helper for people new to archives: pick what to do, then the archive and/or the
// files and folders (typed, or chosen with Browse), then the usual Extract or Add window opens.
DialogWindow {
    id: dlg
    property var backendRef
    property int step: 0
    property int choice: 0
    // where the file pickers start: the folder Koffer shows
    property string baseDir: ""
    signal extractArchive(string path)
    signal createArchive(var paths, string archive)

    title: qsTr("Wizard")
    width: 560
    height: 380

    readonly property bool wantsArchive: choice === 0 || choice === 2
    readonly property bool wantsItems: choice === 1 || choice === 2

    // `selected`: full paths of the selected files (none inside an archive); `folder`: the current folder
    function start(selected, folder) {
        step = 0
        baseDir = folder || backendRef.homeDir()
        var sel = selected || []
        var arcs = sel.filter(function (p) { return backendRef.isArchiveName(p) })
        archiveField.text = arcs.length === 1 ? arcs[0] : ""
        itemsField.text = sel.filter(function (p) { return arcs.length !== 1 || p !== arcs[0] }).join("; ")
        choice = arcs.length === 1 && sel.length === 1 ? 0 : sel.length > 0 ? 1 : 0
        open()
    }

    // the typed items, one per "; "-separated part
    function items() {
        return itemsField.text.split(";").map(function (s) { return s.trim() }).filter(function (s) { return s.length > 0 })
    }
    function absolute(list) { return JSON.parse(backendRef.urlPaths(JSON.stringify(list))) }
    // what is wrong with the input, or "" when Next can go on
    readonly property string problem: {
        if (step !== 1) return ""
        if (wantsArchive) {
            if (archiveField.text.trim() === "") return qsTr("Enter or browse for the archive.")
            if (backendRef.pathKind(archiveField.text) !== "file") return qsTr("The archive does not exist.")
        }
        if (wantsItems) {
            var list = items()
            if (list.length === 0) return qsTr("Enter or browse for the files or folders to pack.")
            for (var i = 0; i < list.length; i++)
                if (backendRef.pathKind(list[i]) === "") return qsTr("Not found: %1").arg(list[i])
        }
        return ""
    }
    function finish() {
        if (problem !== "") return
        var archive = wantsArchive ? absolute([archiveField.text])[0] : ""
        accept()
        if (choice === 0) extractArchive(archive)
        else createArchive(absolute(items()), archive)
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
                spacing: 6
                Label {
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    text: dlg.choice === 1 ? qsTr("Choose the files and folders to put into the new archive. You set the archive name and options in the next window.")
                        : dlg.choice === 2 ? qsTr("Choose the archive, then the files and folders to add to it.")
                        : qsTr("Choose the archive to unpack. You set the destination folder in the next window.")
                }
                MnemonicLabel { label: qsTr("A&rchive:"); buddy: archiveField; visible: dlg.wantsArchive; Layout.topMargin: 6 }
                RowLayout {
                    visible: dlg.wantsArchive
                    Layout.fillWidth: true
                    TextField {
                        id: archiveField
                        objectName: "wizardArchive"
                        Layout.fillWidth: true
                        placeholderText: qsTr("/path/to/archive.zip")
                        onAccepted: if (!dlg.wantsItems) dlg.finish()
                    }
                    Button { text: qsTr("&Browse..."); icon.name: "document-open"; onClicked: archivePicker.open() }
                }
                MnemonicLabel { label: qsTr("&Files and folders (separate several with \";\"):"); buddy: itemsField; visible: dlg.wantsItems; Layout.topMargin: 6 }
                RowLayout {
                    visible: dlg.wantsItems
                    Layout.fillWidth: true
                    TextField {
                        id: itemsField
                        objectName: "wizardItems"
                        Layout.fillWidth: true
                        placeholderText: qsTr("/path/to/folder")
                        onAccepted: dlg.finish()
                    }
                    Button { text: qsTr("F&older..."); icon.name: "folder-open"; onClicked: folderPicker.open() }
                    Button { text: qsTr("Fi&les..."); icon.name: "document-open"; onClicked: filesPicker.open() }
                }
                Label {
                    Layout.fillWidth: true
                    Layout.topMargin: 6
                    wrapMode: Text.Wrap
                    color: Kirigami.Theme.neutralTextColor
                    text: dlg.problem
                }
                Item { Layout.fillHeight: true }
            }
        }
    }

    buttons: [
        Button { text: qsTr("< &Back"); enabled: dlg.step > 0; onClicked: dlg.step = 0 },
        Button {
            text: qsTr("&Next >")
            highlighted: true
            enabled: dlg.step === 0 || dlg.problem === ""
            onClicked: {
                if (dlg.step === 0) {
                    dlg.step = 1
                    if (dlg.wantsArchive && archiveField.text === "") archiveField.forceActiveFocus()
                    else itemsField.forceActiveFocus()
                    return
                }
                dlg.finish()
            }
        },
        Button { text: qsTr("Cancel"); onClicked: dlg.close() }
    ]

    function folderUrl() { return "file://" + encodeURI(dlg.baseDir) }

    FileDialog {
        id: archivePicker
        title: qsTr("Select archive")
        currentFolder: dlg.folderUrl()
        nameFilters: [qsTr("Archives (*.7z *.zip *.rar *.tar *.gz *.tgz *.bz2 *.xz *.zst *.cab *.iso *.jar)"), qsTr("All files (*)")]
        onAccepted: archiveField.text = dlg.absolute([selectedFile.toString()])[0]
    }
    // Browse adds to what is typed, so files from several folders can go in one archive
    function addItems(urls) {
        var list = dlg.items().concat(dlg.absolute(urls))
        itemsField.text = list.filter(function (p, i) { return list.indexOf(p) === i }).join("; ")
    }
    FolderDialog {
        id: folderPicker
        title: qsTr("Select folder")
        currentFolder: dlg.folderUrl()
        onAccepted: dlg.addItems([selectedFolder.toString()])
    }
    FileDialog {
        id: filesPicker
        title: qsTr("Select files")
        currentFolder: dlg.folderUrl()
        fileMode: FileDialog.OpenFiles
        onAccepted: {
            var u = []
            for (var i = 0; i < selectedFiles.length; i++) u.push(selectedFiles[i].toString())
            dlg.addItems(u)
        }
    }
}
