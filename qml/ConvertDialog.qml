import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// "Convert archives": re-pack into another format; originals only go to the trash after the new
// archive has been tested.
DialogWindow {
    id: dlg
    property var backendRef
    property var names: []
    property var formats: []
    property string formatId: "7z"
    readonly property var fmt: {
        for (var i = 0; i < formats.length; i++) if (formats[i].id === formatId) return formats[i]
        return { password: false, encryptNames: false }
    }
    signal startRequested(var names, var spec)
    title: qsTr("Convert archives")
    width: 520

    function openFor(n, label) {
        names = n
        what.text = label
        formats = JSON.parse(backendRef.formats()).filter(function (f) { return f.available })
        var s = JSON.parse(backendRef.settings())
        formatId = s.defaultFormat || "7z"
        method.currentIndex = s.defaultLevel !== undefined ? s.defaultLevel : 3
        pw.text = ""
        encNames.checked = false
        deleteOriginal.checked = false
        open()
    }

    Label { id: what; Layout.fillWidth: true; wrapMode: Text.Wrap; font.bold: true }
    GroupBox {
        title: qsTr("Convert to")
        Layout.fillWidth: true
        GridLayout {
            columns: 4
            Repeater {
                model: dlg.formats
                delegate: RadioButton {
                    required property var modelData
                    text: modelData.label
                    checked: dlg.formatId === modelData.id
                    onClicked: dlg.formatId = modelData.id
                }
            }
        }
    }
    GridLayout {
        columns: 2
        Layout.fillWidth: true
        MnemonicLabel { label: qsTr("Compression &method"); buddy: method }
        ComboBox { id: method; Layout.fillWidth: true; model: [qsTr("Store"), qsTr("Fastest"), qsTr("Fast"), qsTr("Normal"), qsTr("Good"), qsTr("Best")] }
        MnemonicLabel { label: qsTr("New &password (optional)"); buddy: pw; enabled: dlg.fmt.password }
        TextField { id: pw; Layout.fillWidth: true; echoMode: TextInput.Password; enabled: dlg.fmt.password }
    }
    CheckBox { id: encNames; text: qsTr("Encrypt file &names"); enabled: dlg.fmt.encryptNames && pw.text.length > 0 }
    CheckBox { id: deleteOriginal; text: qsTr("Move the original archives to the &trash after converting") }
    Label {
        Layout.fillWidth: true
        wrapMode: Text.Wrap
        opacity: 0.7
        text: qsTr("Each new archive is tested before anything is moved to the trash. Existing files are never overwritten.")
    }

    buttons: [
        Button {
            text: qsTr("OK")
            highlighted: true
            onClicked: {
                var spec = { format: dlg.formatId, level: method.currentIndex, password: dlg.fmt.password ? pw.text : "", encryptNames: encNames.checked && encNames.enabled, deleteOriginal: deleteOriginal.checked }
                dlg.accept()
                dlg.startRequested(dlg.names, spec)
            }
        },
        Button { text: qsTr("Cancel"); onClicked: dlg.close() }
    ]
}
