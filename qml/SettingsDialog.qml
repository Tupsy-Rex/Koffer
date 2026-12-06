import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Dialogs

DialogWindow {
    id: dlg
    property var backendRef
    property var s: ({})
    property var formats: []
    property var addDialogRef
    // drop profiles being edited: [{name, profile, dest}]
    property var drops: []
    property var profileNames: []
    readonly property var dropChoices: [qsTr("Open the Add dialog"), qsTr("Choose a drop profile from a menu")].concat(drops.map(function (d) { return qsTr("Pack with \"%1\"").arg(d.name) }))
    title: qsTr("Settings")
    width: 520
    height: 470

    function openSettings() {
        s = JSON.parse(backendRef.settings())
        formats = JSON.parse(backendRef.formats()).filter(function (f) { return f.available })
        var fi = 0
        for (var i = 0; i < formats.length; i++) if (formats[i].id === s.defaultFormat) fi = i
        fmt.currentIndex = fi
        level.currentIndex = s.defaultLevel || 3
        sub.checked = s.extractToSubfolder !== false
        openAfter.checked = !!s.openAfterExtract
        confirmDel.checked = s.confirmDelete !== false
        notify.checked = s.notifications !== false
        tray.checked = s.trayProgress !== false
        wallet.checked = !!s.kwallet
        safety.checked = s.safetyChecks !== false
        backup.checked = !!s.backupArchives
        hidden.checked = !!s.showHidden
        flat.checked = !!s.flatView
        frosted.checked = !!s.translucent
        restore.checked = !!s.restoreSession
        classicMenu.checked = !!s.classicMenu
        drops = (s.dropProfiles || []).slice()
        if (addDialogRef) {
            addDialogRef.loadProfiles()
            profileNames = addDialogRef.profiles.map(function (p) { return p.name })
        }
        dropName.text = ""
        dropDest.text = ""
        dropProfile.currentIndex = 0
        selectDropDefault(s.dropDefault || "")
        tabs.currentIndex = 0
        open()
    }
    function selectDropDefault(v) {
        var i = v === "menu" ? 1 : 0
        for (var k = 0; k < drops.length; k++) if (drops[k].name === v) i = k + 2
        dropDefault.currentIndex = i
    }
    function dropDefaultValue() {
        var i = dropDefault.currentIndex
        return i === 1 ? "menu" : i >= 2 && drops[i - 2] ? drops[i - 2].name : ""
    }
    // adds a drop profile, replacing one with the same name; keeps the default choice
    function addDrop(name, profile, dest) {
        name = name.trim()
        if (!name.length) return false
        var keep = dropDefaultValue()
        drops = drops.filter(function (d) { return d.name !== name }).concat([{ name: name, profile: profile, dest: dest.trim() }])
        selectDropDefault(keep)
        return true
    }
    function removeDrop(name) {
        var keep = dropDefaultValue()
        drops = drops.filter(function (d) { return d.name !== name })
        selectDropDefault(keep)
    }

    TabBar {
        id: tabs
        Layout.fillWidth: true
        TabButton { text: qsTr("Compression") }
        TabButton { text: qsTr("Paths") }
        TabButton { text: qsTr("Interface") }
        TabButton { text: qsTr("Dropping") }
    }
    StackLayout {
        currentIndex: tabs.currentIndex
        Layout.fillWidth: true
        Layout.fillHeight: true
        GridLayout {
            columns: 2
            MnemonicLabel { label: qsTr("Default archive &format"); buddy: fmt }
            ComboBox { id: fmt; model: dlg.formats; textRole: "label"; Layout.fillWidth: true }
            MnemonicLabel { label: qsTr("Default &compression"); buddy: level }
            ComboBox { id: level; model: ["Store", "Fastest", "Fast", "Normal", "Good", "Best"]; Layout.fillWidth: true }
            Item { Layout.fillHeight: true }
        }
        ColumnLayout {
            CheckBox { id: sub; text: qsTr("Extract to a &subfolder named after the archive") }
            CheckBox { id: openAfter; text: qsTr("&Open the destination folder after extraction") }
            Item { Layout.fillHeight: true }
        }
        ColumnLayout {
            CheckBox { id: hidden; text: qsTr("Show &hidden files") }
            CheckBox { id: flat; text: qsTr("&Flat folders view inside archives") }
            CheckBox { id: restore; text: qsTr("Reopen the &tabs of the last session") }
            CheckBox { id: frosted; text: qsTr("F&rosted translucent window (blurs the desktop behind it)") }
            CheckBox { id: classicMenu; text: qsTr("Classic &menu bar instead of the menu button (Ctrl+M)") }
            CheckBox { id: confirmDel; text: qsTr("&Confirm before moving files to the trash") }
            CheckBox { id: notify; text: qsTr("Show desktop &notifications when long operations finish") }
            CheckBox { id: tray; text: qsTr("Show progress in a Plasma notification instead of a &window") }
            CheckBox { id: wallet; text: qsTr("Fill in archive passwords saved in &KWallet") }
            CheckBox { id: safety; text: qsTr("&Warn before extracting archives that look unsafe") }
            CheckBox { id: backup; text: qsTr("Keep a &backup copy (name.bak) before changing an archive") }
            Item { Layout.fillHeight: true }
        }
        ColumnLayout {
            GridLayout {
                columns: 2
                Layout.fillWidth: true
                MnemonicLabel { label: qsTr("When files are &dropped on a folder"); buddy: dropDefault }
                ComboBox { id: dropDefault; objectName: "dropDefault"; model: dlg.dropChoices; Layout.fillWidth: true }
            }
            Label { text: qsTr("Drop profiles"); font.bold: true; Layout.topMargin: 6 }
            Frame {
                Layout.fillWidth: true
                Layout.fillHeight: true
                padding: 2
                ListView {
                    id: dropList
                    anchors.fill: parent
                    clip: true
                    model: dlg.drops
                    delegate: RowLayout {
                        required property var modelData
                        width: dropList.width
                        Label {
                            Layout.fillWidth: true
                            Layout.leftMargin: 6
                            elide: Text.ElideRight
                            text: qsTr("%1: %2 into %3").arg(modelData.name).arg(modelData.profile)
                                  .arg(modelData.dest || qsTr("the folder shown"))
                        }
                        ToolButton { icon.name: "list-remove"; ToolTip.text: qsTr("Remove"); ToolTip.visible: hovered; onClicked: dlg.removeDrop(modelData.name) }
                    }
                    Label {
                        anchors.centerIn: parent
                        visible: dlg.drops.length === 0
                        opacity: 0.6
                        text: qsTr("None yet: files dropped on a folder open the Add dialog")
                    }
                }
            }
            GridLayout {
                columns: 3
                Layout.fillWidth: true
                MnemonicLabel { label: qsTr("Na&me"); buddy: dropName }
                TextField { id: dropName; Layout.fillWidth: true; Layout.columnSpan: 2; placeholderText: qsTr("e.g. Backup to Archives") }
                MnemonicLabel { label: qsTr("Com&pression profile"); buddy: dropProfile }
                ComboBox { id: dropProfile; model: dlg.profileNames; Layout.fillWidth: true; Layout.columnSpan: 2 }
                MnemonicLabel { label: qsTr("Save &into"); buddy: dropDest }
                TextField { id: dropDest; Layout.fillWidth: true; placeholderText: qsTr("The folder shown in Koffer") }
                Button { icon.name: "document-open-folder"; ToolTip.text: qsTr("Choose a folder"); ToolTip.visible: hovered; onClicked: destPicker.open() }
                Item { Layout.columnSpan: 2; Layout.fillWidth: true }
                Button {
                    text: qsTr("&Add profile")
                    icon.name: "list-add"
                    enabled: dropName.text.trim().length > 0 && dlg.profileNames.length > 0
                    onClicked: if (dlg.addDrop(dropName.text, dropProfile.currentText, dropDest.text)) { dropName.text = ""; dropDest.text = "" }
                }
            }
        }
    }

    buttons: [
        Button {
            text: qsTr("OK")
            highlighted: true
            onClicked: {
                dlg.backendRef.saveSettings(JSON.stringify({
                    defaultFormat: dlg.formats[fmt.currentIndex] ? dlg.formats[fmt.currentIndex].id : "7z",
                    defaultLevel: level.currentIndex, extractToSubfolder: sub.checked, openAfterExtract: openAfter.checked,
                    confirmDelete: confirmDel.checked, showHidden: hidden.checked, flatView: flat.checked, notifications: notify.checked, trayProgress: tray.checked, kwallet: wallet.checked, safetyChecks: safety.checked, backupArchives: backup.checked, translucent: frosted.checked, restoreSession: restore.checked, classicMenu: classicMenu.checked,
                    dropProfiles: dlg.drops, dropDefault: dlg.dropDefaultValue()
                }))
                dlg.accept()
            }
        },
        Button { text: qsTr("Cancel"); onClicked: dlg.close() }
    ]

    FolderDialog {
        id: destPicker
        onAccepted: dropDest.text = JSON.parse(dlg.backendRef.urlPaths(JSON.stringify([selectedFolder.toString()])))[0] || ""
    }
}
