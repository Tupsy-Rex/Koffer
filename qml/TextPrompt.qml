import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// Single-line input: masks, folder names, passwords.
DialogWindow {
    id: dlg
    property var callback: null
    width: 380

    function ask(t, label, value, cb) {
        title = t
        lbl.text = label
        field.echoMode = TextInput.Normal
        field.text = value
        callback = cb
        open()
        field.forceActiveFocus()
        field.selectAll()
    }
    function askPassword(t, label, cb) {
        ask(t, label, "", cb)
        field.echoMode = TextInput.Password
    }
    function submit() {
        var f = callback
        dlg.accept()
        if (f) f(field.text)
    }

    Label { id: lbl; Layout.fillWidth: true; wrapMode: Text.Wrap }
    TextField { id: field; Layout.fillWidth: true; onAccepted: dlg.submit() }

    buttons: [
        Button { text: qsTr("OK"); highlighted: true; onClicked: dlg.submit() },
        Button { text: qsTr("Cancel"); onClicked: dlg.close() }
    ]
}
