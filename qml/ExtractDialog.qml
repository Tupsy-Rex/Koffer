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
    // what extracting would do at the destination (ops::ExtractPlan), or null while working it out
    property var plan: null
    // changes whenever an option that affects the plan changes
    readonly property string planKey: visible ? JSON.stringify(options()) : ""
    onPlanKeyChanged: if (visible) planTimer.restart()

    Timer {
        id: planTimer
        interval: 250
        onTriggered: dlg.backendRef.planExtract(JSON.stringify(dlg.names), JSON.stringify(dlg.options()))
    }
    Connections {
        target: dlg.backendRef
        function onExtractPlanReady(info) { dlg.plan = JSON.parse(info) }
    }

    function plural(n, one, many) { return n + " " + (n === 1 ? one : many) }
    // "3 new, 2 will ask before replacing, 1 skipped" for the line under the options
    function planText(p) {
        if (!p || p.unavailable !== undefined) return ""
        var total = p.new + p.replace + p.ask + p.rename + p.skip + p.problem
        if (total === 0) return qsTr("Nothing to extract")
        if (p.new === total) return p.mergedFolders > 0
            ? qsTr("All %1 are new; merged into %2").arg(plural(total, "file", "files")).arg(plural(p.mergedFolders, "existing folder", "existing folders"))
            : qsTr("All %1 are new at the destination").arg(plural(total, "file", "files"))
        var parts = []
        if (p.new) parts.push(qsTr("%1 new").arg(p.new))
        if (p.ask) parts.push(qsTr("%1 already there (you will be asked)").arg(p.ask))
        if (p.replace) parts.push(qsTr("%1 replaced").arg(p.replace))
        if (p.rename) parts.push(qsTr("%1 renamed").arg(p.rename))
        if (p.skip) parts.push(qsTr("%1 skipped").arg(p.skip))
        if (p.problem) parts.push(plural(p.problem, qsTr("cannot be written"), qsTr("cannot be written")))
        return parts.join(", ")
    }
    function actionText(a) {
        return a === "problem" ? qsTr("Cannot write") : a === "ask" ? qsTr("Will ask") : a === "replace" ? qsTr("Replace")
            : a === "rename" ? qsTr("Rename") : a === "skip" ? qsTr("Skip") : qsTr("New")
    }
    function actionIcon(a) {
        return a === "problem" ? "dialog-error" : a === "ask" ? "dialog-question" : a === "replace" ? "document-save"
            : a === "rename" ? "edit-rename" : a === "skip" ? "media-skip-forward" : "document-new"
    }
    function sizeTime(size, time) {
        if (size === null || size === undefined) return ""
        var s = Qt.locale().formattedDataSize(size)
        return time ? s + ", " + new Date(time * 1000).toLocaleString(Qt.locale(), Locale.ShortFormat) : s
    }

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
        plan = null
        loadDirs(defaults.dest || "")
        open()
        planTimer.restart()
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

    // collision preview: what happens at the destination, before anything is written
    RowLayout {
        Layout.fillWidth: true
        visible: dlg.planText(dlg.plan) !== ""
        spacing: 6
        Kirigami.Icon {
            implicitWidth: 16
            implicitHeight: 16
            source: !dlg.plan ? "" : dlg.plan.problem > 0 ? "dialog-error" : (dlg.plan.ask + dlg.plan.replace + dlg.plan.rename) > 0 ? "dialog-warning" : "dialog-ok"
        }
        Label {
            objectName: "planSummary"
            Layout.fillWidth: true
            text: dlg.planText(dlg.plan)
            elide: Text.ElideRight
        }
        Button {
            text: qsTr("Details...")
            visible: !!dlg.plan && !!dlg.plan.rows && dlg.plan.rows.length > 0
            onClicked: planWindow.open()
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

    // the files that are not simply new, with what happens to each
    Window {
        id: planWindow
        title: qsTr("Files at the destination")
        transientParent: dlg
        flags: Qt.Dialog
        width: 640
        height: 380
        color: planSys.window
        SystemPalette { id: planSys; colorGroup: SystemPalette.Active }
        function open() { visible = true; raise(); requestActivate() }
        Shortcut { sequences: [StandardKey.Cancel]; enabled: planWindow.active; onActivated: planWindow.close() }
        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 12
            spacing: 8
            Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: dlg.planText(dlg.plan) + (dlg.plan && dlg.plan.truncated ? qsTr(" (only the first %1 are listed)").arg(dlg.plan.rows.length) : "")
            }
            Frame {
                Layout.fillWidth: true
                Layout.fillHeight: true
                padding: 1
                ListView {
                    id: planList
                    anchors.fill: parent
                    clip: true
                    model: dlg.plan && dlg.plan.rows ? dlg.plan.rows : []
                    ScrollBar.vertical: ScrollBar {}
                    delegate: ItemDelegate {
                        required property var modelData
                        width: planList.width
                        contentItem: RowLayout {
                            spacing: 8
                            Kirigami.Icon { implicitWidth: 16; implicitHeight: 16; source: dlg.actionIcon(modelData.action) }
                            Label { text: dlg.actionText(modelData.action); Layout.preferredWidth: 90 }
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 0
                                Label { text: modelData.path; elide: Text.ElideMiddle; Layout.fillWidth: true }
                                Label {
                                    Layout.fillWidth: true
                                    elide: Text.ElideRight
                                    opacity: 0.7
                                    font: Kirigami.Theme.smallFont
                                    text: modelData.reason + (modelData.oldSize !== null && modelData.oldSize !== undefined
                                        ? "  ·  " + qsTr("there: %1  ·  in archive: %2").arg(dlg.sizeTime(modelData.oldSize, modelData.oldTime)).arg(dlg.sizeTime(modelData.newSize, modelData.newTime))
                                        : "")
                                }
                            }
                        }
                    }
                }
            }
            RowLayout {
                Item { Layout.fillWidth: true }
                Button { text: qsTr("Close"); onClicked: planWindow.close() }
            }
        }
    }
}
