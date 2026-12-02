import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

DialogWindow {
    id: dlg
    property var backendRef
    property var s: ({})
    property var formats: []
    title: "Settings"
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
        hidden.checked = !!s.showHidden
        flat.checked = !!s.flatView
        tabs.currentIndex = 0
        open()
    }

    TabBar {
        id: tabs
        Layout.fillWidth: true
        TabButton { text: "Compression" }
        TabButton { text: "Paths" }
        TabButton { text: "File list" }
    }
    StackLayout {
        currentIndex: tabs.currentIndex
        Layout.fillWidth: true
        Layout.fillHeight: true
        GridLayout {
            columns: 2
            Label { text: "Default archive &format" }
            ComboBox { id: fmt; model: dlg.formats; textRole: "label"; Layout.fillWidth: true }
            Label { text: "Default &compression" }
            ComboBox { id: level; model: ["Store", "Fastest", "Fast", "Normal", "Good", "Best"]; Layout.fillWidth: true }
            Item { Layout.fillHeight: true }
        }
        ColumnLayout {
            CheckBox { id: sub; text: "Extract to a &subfolder named after the archive" }
            CheckBox { id: openAfter; text: "&Open the destination folder after extraction" }
            Item { Layout.fillHeight: true }
        }
        ColumnLayout {
            CheckBox { id: hidden; text: "Show &hidden files" }
            CheckBox { id: flat; text: "&Flat folders view inside archives" }
            CheckBox { id: confirmDel; text: "&Confirm before moving files to the trash" }
            Item { Layout.fillHeight: true }
        }
    }

    buttons: [
        Button {
            text: "OK"
            highlighted: true
            onClicked: {
                dlg.backendRef.saveSettings(JSON.stringify({
                    defaultFormat: dlg.formats[fmt.currentIndex] ? dlg.formats[fmt.currentIndex].id : "7z",
                    defaultLevel: level.currentIndex, extractToSubfolder: sub.checked, openAfterExtract: openAfter.checked,
                    confirmDelete: confirmDel.checked, showHidden: hidden.checked, flatView: flat.checked
                }))
                dlg.accept()
            }
        },
        Button { text: "Cancel"; onClicked: dlg.close() }
    ]
}
