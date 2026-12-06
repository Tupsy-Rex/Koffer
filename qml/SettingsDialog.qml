import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

DialogWindow {
    id: dlg
    property var backendRef
    property var s: ({})
    property var formats: []
    title: qsTr("Settings")
    width: 520
    height: 420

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
        tabs.currentIndex = 0
        open()
    }

    TabBar {
        id: tabs
        Layout.fillWidth: true
        TabButton { text: qsTr("Compression") }
        TabButton { text: qsTr("Paths") }
        TabButton { text: qsTr("Interface") }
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
            CheckBox { id: confirmDel; text: qsTr("&Confirm before moving files to the trash") }
            CheckBox { id: notify; text: qsTr("Show desktop &notifications when long operations finish") }
            CheckBox { id: tray; text: qsTr("Show progress in a Plasma notification instead of a &window") }
            CheckBox { id: wallet; text: qsTr("Fill in archive passwords saved in &KWallet") }
            CheckBox { id: safety; text: qsTr("&Warn before extracting archives that look unsafe") }
            CheckBox { id: backup; text: qsTr("Keep a &backup copy (name.bak) before changing an archive") }
            Item { Layout.fillHeight: true }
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
                    confirmDelete: confirmDel.checked, showHidden: hidden.checked, flatView: flat.checked, notifications: notify.checked, trayProgress: tray.checked, kwallet: wallet.checked, safetyChecks: safety.checked, backupArchives: backup.checked, translucent: frosted.checked, restoreSession: restore.checked
                }))
                dlg.accept()
            }
        },
        Button { text: qsTr("Cancel"); onClicked: dlg.close() }
    ]
}
