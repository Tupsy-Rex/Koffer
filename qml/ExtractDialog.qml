import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

// "Extraction path and options"
DialogWindow {
    id: dlg
    property var backendRef
    property var names: []
    property var d: ({})
    property var browse: ({ path: "", dirs: [] })
    signal startRequested(var names, var opts)

    title: qsTr("Extraction path and options")
    width: 720
    height: 520

    function openFor(n, defaults) {
        names = n
        d = defaults
        dest.model = defaults.history || []
        dest.editText = defaults.dest || ""
        upd.currentIndex = defaults.update || 0
        ow.currentIndex = defaults.overwrite || 0
        keepBroken.checked = !!defaults.keepBroken
        openAfter.checked = !!defaults.openAfter
        subfolders.checked = defaults.subfolders !== false
        paths.currentIndex = 0
        delArchive.currentIndex = defaults.deleteArchive || 0
        tabs.currentIndex = 0
        loadDirs(defaults.dest || "")
        open()
        dest.forceActiveFocus()
    }
    function loadDirs(p) { browse = JSON.parse(backendRef.listDirs(p)) }
    function joinPath(a, b) { return a === "/" ? "/" + b : a + "/" + b }

    function options() {
        return {
            dest: dest.editText.trim(), update: upd.currentIndex, overwrite: ow.currentIndex,
            paths: paths.currentIndex, keepBroken: keepBroken.checked, openAfter: openAfter.checked,
            subfolders: d.multiple ? subfolders.checked : false, deleteArchive: d.inArchive ? 0 : delArchive.currentIndex
        }
    }

    TabBar {
        id: tabs
        Layout.fillWidth: true
        TabButton { text: qsTr("General") }
        TabButton { text: qsTr("Advanced") }
    }

    StackLayout {
        currentIndex: tabs.currentIndex
        Layout.fillWidth: true
        Layout.fillHeight: true

        RowLayout {
            spacing: 12
            ColumnLayout {
                Layout.preferredWidth: 330
                Layout.fillHeight: true
                spacing: 8
                MnemonicLabel { label: qsTr("&Destination path (will be created if it does not exist)"); buddy: dest }
                ComboBox {
                    id: dest
                    Layout.fillWidth: true
                    editable: true
                    onAccepted: dlg.loadDirs(editText)
                }
                GroupBox {
                    title: qsTr("Update mode")
                    Layout.fillWidth: true
                    ColumnLayout {
                        ButtonGroup { id: updGroup }
                        property int currentIndex: 0
                        id: upd
                        RadioButton { text: qsTr("Extract and &replace files"); ButtonGroup.group: updGroup; checked: upd.currentIndex === 0; onClicked: upd.currentIndex = 0 }
                        RadioButton { text: qsTr("Extract and &update files"); ButtonGroup.group: updGroup; checked: upd.currentIndex === 1; onClicked: upd.currentIndex = 1 }
                        RadioButton { text: qsTr("&Fresh existing files only"); ButtonGroup.group: updGroup; checked: upd.currentIndex === 2; onClicked: upd.currentIndex = 2 }
                    }
                }
                GroupBox {
                    title: qsTr("Overwrite mode")
                    Layout.fillWidth: true
                    ColumnLayout {
                        id: ow
                        property int currentIndex: 0
                        ButtonGroup { id: owGroup }
                        RadioButton { text: qsTr("&Ask before overwrite"); ButtonGroup.group: owGroup; checked: ow.currentIndex === 0; onClicked: ow.currentIndex = 0 }
                        RadioButton { text: qsTr("&Overwrite without prompt"); ButtonGroup.group: owGroup; checked: ow.currentIndex === 1; onClicked: ow.currentIndex = 1 }
                        RadioButton { text: qsTr("S&kip existing files"); ButtonGroup.group: owGroup; checked: ow.currentIndex === 2; onClicked: ow.currentIndex = 2 }
                        RadioButton { text: qsTr("Rena&me automatically"); ButtonGroup.group: owGroup; checked: ow.currentIndex === 3; onClicked: ow.currentIndex = 3 }
                    }
                }
                GroupBox {
                    title: qsTr("Miscellaneous")
                    Layout.fillWidth: true
                    ColumnLayout {
                        CheckBox { id: keepBroken; text: qsTr("Keep &broken files") }
                        CheckBox { id: openAfter; text: qsTr("Display files in file &manager") }
                        CheckBox { id: subfolders; text: qsTr("Extract archives to &subfolders"); visible: !!dlg.d.multiple }
                    }
                }
                Item { Layout.fillHeight: true }
                Button {
                    text: qsTr("Sa&ve settings")
                    onClicked: dlg.backendRef.saveSettings(JSON.stringify({ overwrite: ow.currentIndex, update: upd.currentIndex, keepBroken: keepBroken.checked, openAfterExtract: openAfter.checked, deleteArchive: delArchive.currentIndex }))
                }
            }
            ColumnLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 6
                RowLayout {
                    Layout.alignment: Qt.AlignRight
                    Button { text: qsTr("&Show"); icon.name: "document-open-folder"; onClicked: Qt.openUrlExternally("file://" + dlg.browse.path) }
                    Button {
                        text: qsTr("&New folder")
                        icon.name: "folder-new"
                        onClicked: newFolder.ask("New folder", "Folder name:", "New folder", function (n) {
                            var p = dlg.backendRef.makeDir(dlg.browse.path, n)
                            if (p.length) { dest.editText = p; dlg.loadDirs(p) }
                        })
                    }
                }
                Frame {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    padding: 1
                    ColumnLayout {
                        anchors.fill: parent
                        spacing: 0
                        RowLayout {
                            Layout.fillWidth: true
                            Layout.margins: 4
                            ToolButton { icon.name: "go-up"; enabled: !!dlg.browse.parent; onClicked: { dest.editText = dlg.browse.parent; dlg.loadDirs(dlg.browse.parent) } }
                            ToolButton { icon.name: "go-home"; onClicked: { dest.editText = dlg.browse.home; dlg.loadDirs(dlg.browse.home) } }
                            Label { Layout.fillWidth: true; text: dlg.browse.path; elide: Text.ElideMiddle }
                        }
                        ListView {
                            id: dirList
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            clip: true
                            model: dlg.browse.dirs
                            ScrollBar.vertical: ScrollBar {}
                            delegate: ItemDelegate {
                                required property string modelData
                                required property int index
                                width: dirList.width
                                text: modelData
                                icon.name: "folder"
                                highlighted: dest.editText === dlg.joinPath(dlg.browse.path, modelData)
                                onClicked: dest.editText = dlg.joinPath(dlg.browse.path, modelData)
                                onDoubleClicked: { var p = dlg.joinPath(dlg.browse.path, modelData); dest.editText = p; dlg.loadDirs(p) }
                            }
                        }
                    }
                }
            }
        }

        ColumnLayout {
            spacing: 8
            GroupBox {
                title: qsTr("File paths")
                Layout.fillWidth: true
                enabled: !!dlg.d.inArchive
                ColumnLayout {
                    id: paths
                    property int currentIndex: 0
                    ButtonGroup { id: pathGroup }
                    RadioButton { text: qsTr("Extract &relative paths"); ButtonGroup.group: pathGroup; checked: paths.currentIndex === 0; onClicked: paths.currentIndex = 0 }
                    RadioButton { text: qsTr("Extract &full paths"); ButtonGroup.group: pathGroup; checked: paths.currentIndex === 1; onClicked: paths.currentIndex = 1 }
                    RadioButton { text: qsTr("Do &not extract paths"); ButtonGroup.group: pathGroup; checked: paths.currentIndex === 2; onClicked: paths.currentIndex = 2 }
                }
            }
            GroupBox {
                title: qsTr("Delete archive")
                Layout.fillWidth: true
                enabled: !dlg.d.inArchive
                ColumnLayout {
                    id: delArchive
                    property int currentIndex: 0
                    ButtonGroup { id: delGroup }
                    RadioButton { text: qsTr("Ne&ver"); ButtonGroup.group: delGroup; checked: delArchive.currentIndex === 0; onClicked: delArchive.currentIndex = 0 }
                    RadioButton { text: qsTr("Ask for &confirmation"); ButtonGroup.group: delGroup; checked: delArchive.currentIndex === 1; onClicked: delArchive.currentIndex = 1 }
                    RadioButton { text: qsTr("Al&ways (move to trash)"); ButtonGroup.group: delGroup; checked: delArchive.currentIndex === 2; onClicked: delArchive.currentIndex = 2 }
                }
            }
            Item { Layout.fillHeight: true }
        }
    }

    buttons: [
        Button {
            text: qsTr("OK")
            highlighted: true
            enabled: dest.editText.trim().length > 0
            onClicked: {
                var o = dlg.options()
                dlg.accept()
                dlg.startRequested(dlg.names, o)
            }
        },
        Button { text: qsTr("Cancel"); onClicked: dlg.close() }
    ]

    TextPrompt { id: newFolder; transientParent: dlg }
}
