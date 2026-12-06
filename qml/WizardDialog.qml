import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Dialogs
import org.kde.kirigami as Kirigami

// Helper for people new to archives, all on one page: pick what to do, then the archive, the
// destination or the files and folders (typed, or chosen with Browse). Unpacking starts right
// away; creating and adding open the Add window for the name and options.
DialogWindow {
    id: dlg
    property var backendRef
    property int choice: 0
    // where the file pickers start: the folder Koffer shows
    property string baseDir: ""
    // the destination follows the archive until it is edited by hand
    property bool destEdited: false
    // the archive Koffer has open ({path, name}), used as is
    property var current: ({})
    // the archive is already known (open, or the one selected): shown as a name, not a field
    property bool fixedArchive: false
    readonly property bool inCurrent: fixedArchive && !!current.path
    signal extractArchive(string path, string dest)
    signal createArchive(var paths, string archive)

    title: qsTr("Wizard")
    width: 620
    height: 290

    readonly property bool wantsArchive: choice === 0 || choice === 2
    readonly property bool wantsDest: choice === 0
    readonly property bool wantsItems: choice === 1 || choice === 2

    // `selected`: full paths of the selected files (none inside an archive); `folder`: the current
    // folder; `openArchive`: {path, name} of the archive Koffer shows, or {}
    function start(selected, folder, openArchive) {
        baseDir = folder || backendRef.homeDir()
        current = openArchive || {}
        var sel = selected || []
        var arcs = sel.filter(function (p) { return backendRef.isArchiveName(p) })
        destEdited = false
        archiveField.text = current.path ? "" : arcs.length === 1 ? arcs[0] : ""
        fixedArchive = !!current.path || archiveField.text !== ""
        itemsField.text = sel.filter(function (p) { return arcs.length !== 1 || p !== arcs[0] }).join("; ")
        choice = fixedArchive && (current.path || sel.length === 1) ? 0 : sel.length > 0 ? 1 : 0
        suggestDest()
        open()
        if (wantsArchive && !fixedArchive) archiveField.forceActiveFocus()
    }
    // the archive's name as shown, and its path ("" for the open one, which is used as is)
    readonly property string archiveName: inCurrent ? current.name : archiveField.text.trim().replace(/.*\//, "")
    function changeArchive() {
        fixedArchive = false
        current = {}
        archiveField.forceActiveFocus()
    }
    function suggestDest() {
        if (!destEdited) destField.text = backendRef.wizardExtractDest(inCurrent ? current.name : archiveField.text.trim())
    }

    // the typed items, one per ";"-separated part
    function items() {
        return itemsField.text.split(";").map(function (s) { return s.trim() }).filter(function (s) { return s.length > 0 })
    }
    function absolute(list) { return JSON.parse(backendRef.urlPaths(JSON.stringify(list))) }
    // what is wrong with the input, or "" when the wizard can go on
    readonly property string problem: {
        if (wantsArchive) {
            if (!inCurrent && archiveField.text.trim() === "") return qsTr("Enter or browse for the archive.")
            if (!inCurrent && backendRef.pathKind(archiveField.text) !== "file") return qsTr("The archive does not exist.")
        }
        if (wantsDest) {
            if (destField.text.trim() === "") return qsTr("Enter or browse for the destination folder.")
            if (backendRef.pathKind(destField.text) === "file") return qsTr("The destination is a file, not a folder.")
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
        var archive = !wantsArchive ? "" : inCurrent ? current.path : absolute([archiveField.text])[0]
        accept()
        // "" unpacks the archive Koffer has open
        if (choice === 0) extractArchive(inCurrent ? "" : archive, absolute([destField.text])[0])
        else createArchive(absolute(items()), archive)
    }

    RowLayout {
        spacing: 16
        Layout.fillWidth: true
        Layout.fillHeight: true
        Kirigami.Icon { source: "tools-wizard"; implicitWidth: 64; implicitHeight: 64; Layout.alignment: Qt.AlignTop }
        ColumnLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 6
            Label { text: qsTr("What would you like to do?"); font.bold: true }
            ButtonGroup { id: g }
            RowLayout {
                spacing: 12
                RadioButton { text: qsTr("&Unpack an archive"); ButtonGroup.group: g; checked: dlg.choice === 0; onClicked: dlg.choice = 0 }
                RadioButton { text: qsTr("&Create a new archive"); ButtonGroup.group: g; checked: dlg.choice === 1; onClicked: dlg.choice = 1 }
                RadioButton { text: qsTr("A&dd to an archive"); ButtonGroup.group: g; checked: dlg.choice === 2; onClicked: dlg.choice = 2 }
            }
            Kirigami.Separator { Layout.fillWidth: true; Layout.topMargin: 4; Layout.bottomMargin: 4 }

            // a known archive: just its name, with a way to pick another
            RowLayout {
                visible: dlg.wantsArchive && dlg.fixedArchive
                Layout.fillWidth: true
                Kirigami.Icon { source: "package-x-generic"; implicitWidth: 22; implicitHeight: 22 }
                Label {
                    objectName: "wizardArchiveName"
                    Layout.fillWidth: true
                    text: qsTr("Archive: <b>%1</b>").arg(dlg.archiveName)
                    textFormat: Text.StyledText
                    elide: Text.ElideMiddle
                }
                Button { text: qsTr("C&hange..."); flat: true; onClicked: dlg.changeArchive() }
            }
            MnemonicLabel { label: qsTr("A&rchive:"); buddy: archiveField; visible: dlg.wantsArchive && !dlg.fixedArchive }
            RowLayout {
                visible: dlg.wantsArchive && !dlg.fixedArchive
                Layout.fillWidth: true
                TextField {
                    id: archiveField
                    objectName: "wizardArchive"
                    Layout.fillWidth: true
                    placeholderText: qsTr("/path/to/archive.zip")
                    onTextChanged: dlg.suggestDest()
                    onAccepted: dlg.finish()
                }
                Button { text: qsTr("&Browse..."); icon.name: "document-open"; onClicked: archivePicker.open() }
            }

            MnemonicLabel { label: qsTr("&Extract to:"); buddy: destField; visible: dlg.wantsDest }
            RowLayout {
                visible: dlg.wantsDest
                Layout.fillWidth: true
                TextField {
                    id: destField
                    objectName: "wizardDest"
                    Layout.fillWidth: true
                    onTextEdited: dlg.destEdited = true
                    onAccepted: dlg.finish()
                }
                Button { text: qsTr("Br&owse..."); icon.name: "folder-open"; onClicked: destPicker.open() }
            }

            MnemonicLabel { label: qsTr("&Files and folders (separate several with \";\"):"); buddy: itemsField; visible: dlg.wantsItems }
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
                Layout.topMargin: 4
                wrapMode: Text.Wrap
                color: dlg.problem ? Kirigami.Theme.neutralTextColor : Kirigami.Theme.disabledTextColor
                text: dlg.problem || (dlg.choice === 0 ? qsTr("The archive is unpacked into this folder, which is created if needed.")
                                    : qsTr("The next window asks for the archive's name, format and options."))
            }
            Item { Layout.fillHeight: true }
        }
    }

    buttons: [
        Button {
            text: dlg.choice === 0 ? qsTr("&Extract") : qsTr("&Next >")
            icon.name: dlg.choice === 0 ? "archive-extract" : "go-next"
            highlighted: true
            enabled: dlg.problem === ""
            onClicked: dlg.finish()
        },
        Button { text: qsTr("Cancel"); onClicked: dlg.close() }
    ]

    function folderUrl(p) { return "file://" + encodeURI(p || dlg.baseDir) }

    FileDialog {
        id: archivePicker
        title: qsTr("Select archive")
        currentFolder: dlg.folderUrl()
        nameFilters: [qsTr("Archives (*.7z *.zip *.rar *.tar *.gz *.tgz *.bz2 *.xz *.zst *.cab *.iso *.jar)"), qsTr("All files (*)")]
        onAccepted: archiveField.text = dlg.absolute([selectedFile.toString()])[0]
    }
    FolderDialog {
        id: destPicker
        title: qsTr("Extract to")
        currentFolder: dlg.folderUrl(dlg.backendRef ? dlg.backendRef.homeDir() : "")
        onAccepted: {
            destField.text = dlg.absolute([selectedFolder.toString()])[0]
            dlg.destEdited = true
        }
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
